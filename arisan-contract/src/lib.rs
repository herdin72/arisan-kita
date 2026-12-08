#![no_std]
//! ArisanKita — arisan (rotating savings group) on Soroban.
//!
//! * Each member contributes a fixed amount in **Rupiah (IDR)** every round,
//!   paid in a Stellar token (USDC or XLM). The token's USD price comes from
//!   the **Reflector** oracle and the USD price of IDR from a SEP-40 FX feed
//!   (Reflector FX when it lists IDR, otherwise our IDR rate adapter); the
//!   rate is locked at the start of each round.
//! * The payout order is drawn on-chain ("kocok arisan") with the Soroban PRNG
//!   when the group starts, so the organiser cannot rig it.
//! * Every member locks one round of collateral when joining. If someone does
//!   not pay before the round deadline, anyone can trigger the payout and the
//!   missing share is taken from that member's collateral. Defaults are
//!   recorded on-chain. The organiser never holds the money ("bandar kabur"
//!   is impossible): funds only move by the contract rules.

use soroban_sdk::{
    contract, contractclient, contracterror, contractimpl, contracttype, panic_with_error,
    symbol_short, token, Address, Env, Symbol, Vec,
};

// ---------- Reflector (SEP-40) interface ----------

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Asset {
    Stellar(Address),
    Other(Symbol),
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PriceData {
    pub price: i128,
    pub timestamp: u64,
}

#[allow(dead_code)]
#[contractclient(name = "ReflectorClient")]
pub trait Reflector {
    fn lastprice(env: Env, asset: Asset) -> Option<PriceData>;
    fn decimals(env: Env) -> u32;
}

// ---------- types ----------

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum Error {
    NotMember = 1,
    AlreadyJoined = 2,
    WrongStatus = 3,
    NotAllJoined = 4,
    AlreadyPaid = 5,
    RoundNotFinished = 6,
    NoPrice = 7,
    StalePrice = 8,
    InvalidConfig = 9,
    NothingToWithdraw = 10,
}

#[contracttype]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Status {
    Open,
    Active,
    Done,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Config {
    pub organizer: Address,
    pub token: Address,
    pub token_decimals: u32,
    /// Reflector symbol of the payment token, e.g. "USDC" or "XLM"
    pub token_symbol: Symbol,
    /// SEP-40 feed with the USD price of IDR (Reflector FX when it lists IDR,
    /// otherwise the IDR rate adapter contract)
    pub fx_oracle: Address,
    /// Reflector CEX/DEX feed with the USD price of the payment token
    pub price_oracle: Address,
    pub members: Vec<Address>,
    /// contribution per round in whole Rupiah
    pub contribution_idr: i128,
    /// length of one round in seconds
    pub period: u64,
    /// maximum accepted age of the oracle price in seconds
    pub max_price_age: u64,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RoundInfo {
    pub round: u32,
    pub winner: Address,
    pub amount: i128,
    pub deadline: u64,
    pub paid: Vec<Address>,
}

#[contracttype]
enum DataKey {
    Config,
    Status,
    Joined,
    Order,
    Round,
    RoundAmount,
    Deadline,
    Paid(u32, Address),
    Collateral(Address),
    Defaults(Address),
}

#[contract]
pub struct ArisanKita;

fn cfg(env: &Env) -> Config {
    env.storage().instance().get(&DataKey::Config).unwrap()
}
fn get_status(env: &Env) -> Status {
    env.storage().instance().get(&DataKey::Status).unwrap()
}
fn set_status(env: &Env, s: Status) {
    env.storage().instance().set(&DataKey::Status, &s);
}
fn require_member(env: &Env, c: &Config, who: &Address) {
    if !c.members.contains(who) {
        panic_with_error!(env, Error::NotMember);
    }
}

fn read_price(env: &Env, c: &Config, oracle_id: &Address, sym: Symbol) -> (i128, u32) {
    let oracle = ReflectorClient::new(env, oracle_id);
    let p = oracle
        .lastprice(&Asset::Other(sym))
        .unwrap_or_else(|| panic_with_error!(env, Error::NoPrice));
    let now = env.ledger().timestamp();
    if p.price <= 0 || now > p.timestamp + c.max_price_age {
        panic_with_error!(env, Error::StalePrice);
    }
    (p.price, oracle.decimals())
}

/// IDR amount -> token base units:
/// USD value of the IDR (fx feed) divided by the USD price of the token (Reflector).
fn idr_to_token(env: &Env, c: &Config, idr: i128) -> i128 {
    let (p_idr, d_idr) = read_price(env, c, &c.fx_oracle, Symbol::new(env, "IDR"));
    let (p_tok, d_tok) = read_price(env, c, &c.price_oracle, c.token_symbol.clone());
    // idr * (p_idr/10^d_idr) / (p_tok/10^d_tok) * 10^token_dec, rounded up
    let num = idr * p_idr * 10i128.pow(d_tok) * 10i128.pow(c.token_decimals);
    let den = 10i128.pow(d_idr) * p_tok;
    (num + den - 1) / den
}

fn open_round(env: &Env, c: &Config, round: u32) {
    let amount = idr_to_token(env, c, c.contribution_idr);
    let s = env.storage().instance();
    s.set(&DataKey::Round, &round);
    s.set(&DataKey::RoundAmount, &amount);
    s.set(&DataKey::Deadline, &(env.ledger().timestamp() + c.period));
}

fn has_paid(env: &Env, round: u32, m: &Address) -> bool {
    env.storage()
        .persistent()
        .has(&DataKey::Paid(round, m.clone()))
}

#[contractimpl]
impl ArisanKita {
    pub fn __constructor(
        env: Env,
        organizer: Address,
        token: Address,
        token_symbol: Symbol,
        fx_oracle: Address,
        price_oracle: Address,
        members: Vec<Address>,
        contribution_idr: i128,
        period: u64,
        max_price_age: u64,
    ) {
        if members.len() < 2 || contribution_idr <= 0 || period == 0 {
            panic_with_error!(&env, Error::InvalidConfig);
        }
        for i in 0..members.len() {
            for j in (i + 1)..members.len() {
                if members.get_unchecked(i) == members.get_unchecked(j) {
                    panic_with_error!(&env, Error::InvalidConfig);
                }
            }
        }
        let token_decimals = token::Client::new(&env, &token).decimals();
        let c = Config {
            organizer,
            token,
            token_decimals,
            token_symbol,
            fx_oracle,
            price_oracle,
            members,
            contribution_idr,
            period,
            max_price_age,
        };
        let s = env.storage().instance();
        s.set(&DataKey::Config, &c);
        s.set(&DataKey::Status, &Status::Open);
        s.set(&DataKey::Joined, &0u32);
    }

    /// Current token amount for one contribution (what a member pays now).
    pub fn quote(env: Env) -> i128 {
        let c = cfg(&env);
        idr_to_token(&env, &c, c.contribution_idr)
    }

    /// Member joins by locking one contribution as collateral.
    pub fn join(env: Env, member: Address) -> i128 {
        member.require_auth();
        let c = cfg(&env);
        require_member(&env, &c, &member);
        if get_status(&env) != Status::Open {
            panic_with_error!(&env, Error::WrongStatus);
        }
        let key = DataKey::Collateral(member.clone());
        if env.storage().persistent().has(&key) {
            panic_with_error!(&env, Error::AlreadyJoined);
        }
        let amount = idr_to_token(&env, &c, c.contribution_idr);
        token::Client::new(&env, &c.token).transfer(
            &member,
            &env.current_contract_address(),
            &amount,
        );
        env.storage().persistent().set(&key, &amount);
        let joined: u32 = env.storage().instance().get(&DataKey::Joined).unwrap();
        env.storage().instance().set(&DataKey::Joined, &(joined + 1));
        env.events().publish((symbol_short!("join"), member), amount);
        amount
    }

    /// Organiser starts the arisan once everyone joined; payout order is drawn on-chain.
    pub fn start(env: Env) -> Vec<Address> {
        let c = cfg(&env);
        c.organizer.require_auth();
        if get_status(&env) != Status::Open {
            panic_with_error!(&env, Error::WrongStatus);
        }
        let joined: u32 = env.storage().instance().get(&DataKey::Joined).unwrap();
        if joined != c.members.len() {
            panic_with_error!(&env, Error::NotAllJoined);
        }
        let mut order = c.members.clone();
        env.prng().shuffle(&mut order); // "kocok arisan"
        env.storage().instance().set(&DataKey::Order, &order);
        set_status(&env, Status::Active);
        open_round(&env, &c, 0);
        env.events().publish((symbol_short!("kocok"),), order.clone());
        order
    }

    /// Member pays this round's contribution.
    pub fn contribute(env: Env, member: Address) {
        member.require_auth();
        let c = cfg(&env);
        require_member(&env, &c, &member);
        if get_status(&env) != Status::Active {
            panic_with_error!(&env, Error::WrongStatus);
        }
        let round: u32 = env.storage().instance().get(&DataKey::Round).unwrap();
        if has_paid(&env, round, &member) {
            panic_with_error!(&env, Error::AlreadyPaid);
        }
        let amount: i128 = env.storage().instance().get(&DataKey::RoundAmount).unwrap();
        token::Client::new(&env, &c.token).transfer(
            &member,
            &env.current_contract_address(),
            &amount,
        );
        env.storage()
            .persistent()
            .set(&DataKey::Paid(round, member.clone()), &true);
        env.events()
            .publish((symbol_short!("bayar"), member, round), amount);
    }

    /// Pays the pot to this round's winner. Anyone can call it once everyone
    /// paid, or after the deadline (unpaid shares are taken from collateral).
    pub fn payout(env: Env) -> Address {
        let c = cfg(&env);
        if get_status(&env) != Status::Active {
            panic_with_error!(&env, Error::WrongStatus);
        }
        let s = env.storage().instance();
        let round: u32 = s.get(&DataKey::Round).unwrap();
        let amount: i128 = s.get(&DataKey::RoundAmount).unwrap();
        let deadline: u64 = s.get(&DataKey::Deadline).unwrap();
        let order: Vec<Address> = s.get(&DataKey::Order).unwrap();
        let after_deadline = env.ledger().timestamp() > deadline;

        let mut pot: i128 = 0;
        for m in c.members.iter() {
            if has_paid(&env, round, &m) {
                pot += amount;
                continue;
            }
            if !after_deadline {
                panic_with_error!(&env, Error::RoundNotFinished);
            }
            let ck = DataKey::Collateral(m.clone());
            let col: i128 = env.storage().persistent().get(&ck).unwrap_or(0);
            let take = if col < amount { col } else { amount };
            env.storage().persistent().set(&ck, &(col - take));
            pot += take;
            let dk = DataKey::Defaults(m.clone());
            let d: u32 = env.storage().persistent().get(&dk).unwrap_or(0);
            env.storage().persistent().set(&dk, &(d + 1));
            env.events()
                .publish((symbol_short!("telat"), m.clone(), round), take);
        }

        let winner = order.get_unchecked(round);
        if pot > 0 {
            token::Client::new(&env, &c.token).transfer(
                &env.current_contract_address(),
                &winner,
                &pot,
            );
        }
        env.events()
            .publish((symbol_short!("menang"), winner.clone(), round), pot);

        let next = round + 1;
        if next >= c.members.len() {
            set_status(&env, Status::Done);
        } else {
            open_round(&env, &c, next);
        }
        winner
    }

    /// After the last round, members take back what is left of their collateral.
    pub fn withdraw_collateral(env: Env, member: Address) -> i128 {
        member.require_auth();
        if get_status(&env) != Status::Done {
            panic_with_error!(&env, Error::WrongStatus);
        }
        let c = cfg(&env);
        let ck = DataKey::Collateral(member.clone());
        let col: i128 = env.storage().persistent().get(&ck).unwrap_or(0);
        if col <= 0 {
            panic_with_error!(&env, Error::NothingToWithdraw);
        }
        env.storage().persistent().set(&ck, &0i128);
        token::Client::new(&env, &c.token).transfer(
            &env.current_contract_address(),
            &member,
            &col,
        );
        col
    }

    // ---------- views ----------

    pub fn config(env: Env) -> Config {
        cfg(&env)
    }
    pub fn status(env: Env) -> Status {
        get_status(&env)
    }
    pub fn order(env: Env) -> Vec<Address> {
        env.storage()
            .instance()
            .get(&DataKey::Order)
            .unwrap_or(Vec::new(&env))
    }
    pub fn round_info(env: Env) -> RoundInfo {
        let c = cfg(&env);
        if get_status(&env) != Status::Active {
            panic_with_error!(&env, Error::WrongStatus);
        }
        let s = env.storage().instance();
        let round: u32 = s.get(&DataKey::Round).unwrap();
        let order: Vec<Address> = s.get(&DataKey::Order).unwrap();
        let mut paid = Vec::new(&env);
        for m in c.members.iter() {
            if has_paid(&env, round, &m) {
                paid.push_back(m);
            }
        }
        RoundInfo {
            round,
            winner: order.get_unchecked(round),
            amount: s.get(&DataKey::RoundAmount).unwrap(),
            deadline: s.get(&DataKey::Deadline).unwrap(),
            paid,
        }
    }
    pub fn collateral(env: Env, member: Address) -> i128 {
        env.storage()
            .persistent()
            .get(&DataKey::Collateral(member))
            .unwrap_or(0)
    }
    pub fn defaults(env: Env, member: Address) -> u32 {
        env.storage()
            .persistent()
            .get(&DataKey::Defaults(member))
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod test;

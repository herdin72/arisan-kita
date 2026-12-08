#![cfg(test)]
extern crate std;

use super::*;
use soroban_sdk::{
    contract, contractimpl,
    testutils::{Address as _, Ledger},
    token::{StellarAssetClient, TokenClient},
    vec, Address, Env, Symbol, Vec,
};

// ---------- mock Reflector FX oracle ----------
#[contract]
pub struct MockOracle;

#[contractimpl]
impl MockOracle {
    pub fn set(env: Env, sym: Symbol, price: i128, ts: u64) {
        env.storage()
            .instance()
            .set(&sym, &PriceData { price, timestamp: ts });
    }
    pub fn lastprice(env: Env, asset: Asset) -> Option<PriceData> {
        match asset {
            Asset::Other(sym) => env.storage().instance().get(&sym),
            Asset::Stellar(_) => None,
        }
    }
    pub fn decimals(_env: Env) -> u32 {
        14
    }
}

// 1 USD = 18,437.27 IDR  ->  1 IDR = 0.00005424 USD (14 decimals)
const IDR_PRICE: i128 = 5_424_000_000;
const CONTRIB_IDR: i128 = 100_000;
const AMOUNT: i128 = 54_240_000; // 5.424 USDC (7 decimals)
const DAY: u64 = 86_400;

struct Setup<'a> {
    env: Env,
    arisan: ArisanKitaClient<'a>,
    token: TokenClient<'a>,
    oracle: MockOracleClient<'a>,
    organizer: Address,
    members: Vec<Address>,
}

fn setup(n: u32) -> Setup<'static> {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_000_000);

    let issuer = Address::generate(&env);
    let sac = env.register_stellar_asset_contract_v2(issuer);
    let token = TokenClient::new(&env, &sac.address());
    let minter = StellarAssetClient::new(&env, &sac.address());

    let oracle_id = env.register(MockOracle, ());
    let oracle = MockOracleClient::new(&env, &oracle_id);
    set_prices(&env, &oracle, 1_000_000);

    let organizer = Address::generate(&env);
    let mut members = Vec::new(&env);
    for _ in 0..n {
        let m = Address::generate(&env);
        minter.mint(&m, &(AMOUNT * 20));
        members.push_back(m);
    }
    let id = env.register(
        ArisanKita,
        (
            organizer.clone(),
            sac.address(),
            Symbol::new(&env, "USDC"),
            oracle_id.clone(),
            oracle_id.clone(),
            members.clone(),
            CONTRIB_IDR,
            7 * DAY,
            DAY,
        ),
    );
    let arisan = ArisanKitaClient::new(&env, &id);
    Setup { env, arisan, token, oracle, organizer, members }
}

const USDC_PRICE: i128 = 100_000_000_000_000; // 1.00 USD
fn set_prices(env: &Env, o: &MockOracleClient, ts: u64) {
    o.set(&Symbol::new(env, "IDR"), &IDR_PRICE, &ts);
    o.set(&Symbol::new(env, "USDC"), &USDC_PRICE, &ts);
}

fn join_all(s: &Setup) {
    for m in s.members.iter() {
        s.arisan.join(&m);
    }
}

#[test]
fn quote_converts_idr_with_reflector_price() {
    let s = setup(3);
    assert_eq!(s.arisan.quote(), AMOUNT);
}

#[test]
fn full_cycle_everyone_pays() {
    let s = setup(3);
    join_all(&s);
    for m in s.members.iter() {
        assert_eq!(s.arisan.collateral(&m), AMOUNT);
    }
    let order = s.arisan.start();
    assert_eq!(order.len(), 3);
    for m in s.members.iter() {
        assert!(order.contains(&m));
    }
    assert_eq!(s.arisan.status(), Status::Active);

    for r in 0..3u32 {
        let info = s.arisan.round_info();
        assert_eq!(info.round, r);
        for m in s.members.iter() {
            s.arisan.contribute(&m);
        }
        let winner = s.arisan.payout();
        assert_eq!(winner, order.get(r).unwrap());
    }
    assert_eq!(s.arisan.status(), Status::Done);

    // each member: paid 3 rounds, received pot of 3 once, collateral back
    for m in s.members.iter() {
        assert_eq!(s.arisan.withdraw_collateral(&m), AMOUNT);
        assert_eq!(s.token.balance(&m), AMOUNT * 20);
    }
    assert_eq!(s.token.balance(&s.arisan.address), 0);
}

#[test]
fn default_is_covered_by_collateral() {
    let s = setup(3);
    join_all(&s);
    let order = s.arisan.start();
    let lazy = s.members.get(0).unwrap();
    for m in s.members.iter() {
        if m != lazy {
            s.arisan.contribute(&m);
        }
    }
    // before deadline: cannot pay out
    assert_eq!(
        s.arisan.try_payout().err().unwrap().unwrap(),
        Error::RoundNotFinished.into()
    );
    // after deadline (and fresh price for the next round)
    let t = s.env.ledger().timestamp() + 7 * DAY + 1;
    s.env.ledger().set_timestamp(t);
    set_prices(&s.env, &s.oracle, t);
    let winner = s.arisan.payout();
    assert_eq!(winner, order.get(0).unwrap());
    assert_eq!(s.arisan.collateral(&lazy), 0);
    assert_eq!(s.arisan.defaults(&lazy), 1);
    // winner still got the full pot of 3 contributions
    let expected_winner_balance = AMOUNT * 20 - AMOUNT /*collateral*/
        - if winner == lazy { 0 } else { AMOUNT } /*own payment*/
        + AMOUNT * 3;
    assert_eq!(s.token.balance(&winner), expected_winner_balance);
}

#[test]
fn second_default_without_collateral_pays_short_pot() {
    let s = setup(2);
    join_all(&s);
    s.arisan.start();
    let lazy = s.members.get(1).unwrap();
    let good = s.members.get(0).unwrap();
    for _ in 0..2 {
        s.arisan.contribute(&good);
        let t = s.env.ledger().timestamp() + 7 * DAY + 1;
        s.env.ledger().set_timestamp(t);
        set_prices(&s.env, &s.oracle, t);
        s.arisan.payout();
    }
    assert_eq!(s.arisan.defaults(&lazy), 2);
    assert_eq!(s.arisan.collateral(&lazy), 0);
    assert_eq!(s.arisan.status(), Status::Done);
    assert_eq!(s.token.balance(&s.arisan.address), AMOUNT); // good's collateral
}

#[test]
fn rejects_non_member_and_double_actions() {
    let s = setup(3);
    let stranger = Address::generate(&s.env);
    assert_eq!(
        s.arisan.try_join(&stranger).err().unwrap().unwrap(),
        Error::NotMember.into()
    );
    let m0 = s.members.get(0).unwrap();
    s.arisan.join(&m0);
    assert_eq!(
        s.arisan.try_join(&m0).err().unwrap().unwrap(),
        Error::AlreadyJoined.into()
    );
    // cannot start before everyone joined
    assert_eq!(
        s.arisan.try_start().err().unwrap().unwrap(),
        Error::NotAllJoined.into()
    );
    s.arisan.join(&s.members.get(1).unwrap());
    s.arisan.join(&s.members.get(2).unwrap());
    s.arisan.start();
    s.arisan.contribute(&m0);
    assert_eq!(
        s.arisan.try_contribute(&m0).err().unwrap().unwrap(),
        Error::AlreadyPaid.into()
    );
    // cannot withdraw collateral while active
    assert_eq!(
        s.arisan.try_withdraw_collateral(&m0).err().unwrap().unwrap(),
        Error::WrongStatus.into()
    );
}

#[test]
fn stale_or_missing_price_is_rejected() {
    let s = setup(2);
    s.env.ledger().set_timestamp(1_000_000 + DAY + 1);
    assert_eq!(
        s.arisan.try_quote().err().unwrap().unwrap(),
        Error::StalePrice.into()
    );
}

#[test]
fn start_requires_organizer_auth() {
    let s = setup(2);
    join_all(&s);
    s.arisan.start();
    let auths = s.env.auths();
    assert_eq!(auths[0].0, s.organizer);
}

#[test]
fn constructor_rejects_bad_config() {
    let env = Env::default();
    let issuer = Address::generate(&env);
    let sac = env.register_stellar_asset_contract_v2(issuer);
    let a = Address::generate(&env);
    let dup = vec![&env, a.clone(), a.clone()];
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        env.register(
            ArisanKita,
            (
                a.clone(),
                sac.address(),
                Symbol::new(&env, "USDC"),
                a.clone(),
                a.clone(),
                dup,
                CONTRIB_IDR,
                DAY,
                DAY,
            ),
        )
    }));
    assert!(r.is_err());
}

#[test]
fn pay_in_xlm_uses_reflector_xlm_price() {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_000_000);
    let issuer = Address::generate(&env);
    let sac = env.register_stellar_asset_contract_v2(issuer);
    let oracle_id = env.register(MockOracle, ());
    let oracle = MockOracleClient::new(&env, &oracle_id);
    oracle.set(&Symbol::new(&env, "IDR"), &IDR_PRICE, &1_000_000);
    oracle.set(&Symbol::new(&env, "XLM"), &25_000_000_000_000, &1_000_000); // 0.25 USD
    let a = Address::generate(&env);
    let b = Address::generate(&env);
    let id = env.register(
        ArisanKita,
        (
            a.clone(),
            sac.address(),
            Symbol::new(&env, "XLM"),
            oracle_id.clone(),
            oracle_id.clone(),
            vec![&env, a, b],
            CONTRIB_IDR,
            DAY,
            DAY,
        ),
    );
    // 5.424 USD / 0.25 = 21.696 XLM
    assert_eq!(ArisanKitaClient::new(&env, &id).quote(), 216_960_000);
}

#[test]
fn missing_token_price_is_rejected() {
    let s = setup(2);
    s.oracle.set(&Symbol::new(&s.env, "USDC"), &USDC_PRICE, &1); // stale
    assert_eq!(
        s.arisan.try_quote().err().unwrap().unwrap(),
        Error::StalePrice.into()
    );
}

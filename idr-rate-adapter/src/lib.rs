#![no_std]
//! IDR rate adapter — a tiny SEP-40-compatible feed for the USD price of IDR.
//! Used only because the Reflector FX feed on testnet does not list IDR
//! (checked 5 Dec 2026: EUR, GBP, CHF, CAD, MXN, ARS, BRL, THB, XAU).
//! An updater posts the Bank Indonesia / ECB reference rate; ArisanKita reads
//! it through the same `lastprice` / `decimals` interface as Reflector, so it
//! can be swapped for Reflector FX the day IDR is listed.
use soroban_sdk::{contract, contracterror, contractimpl, contracttype, panic_with_error, Address, Env, Symbol};

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Asset { Stellar(Address), Other(Symbol) }

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PriceData { pub price: i128, pub timestamp: u64 }

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum Error { BadPrice = 1, JumpTooLarge = 2 }

#[contracttype]
enum Key { Updater, Price }

const DECIMALS: u32 = 14;
/// max change per update: 5% (guards against fat-finger / compromised updater)
const MAX_JUMP_BPS: i128 = 500;

#[contract]
pub struct IdrRateAdapter;

#[contractimpl]
impl IdrRateAdapter {
    pub fn __constructor(env: Env, updater: Address, initial_price: i128) {
        if initial_price <= 0 { panic_with_error!(&env, Error::BadPrice); }
        env.storage().instance().set(&Key::Updater, &updater);
        env.storage().instance().set(&Key::Price, &PriceData { price: initial_price, timestamp: env.ledger().timestamp() });
    }
    /// price = USD per 1 IDR with 14 decimals
    pub fn set_price(env: Env, price: i128) {
        let u: Address = env.storage().instance().get(&Key::Updater).unwrap();
        u.require_auth();
        if price <= 0 { panic_with_error!(&env, Error::BadPrice); }
        let old: PriceData = env.storage().instance().get(&Key::Price).unwrap();
        let diff = if price > old.price { price - old.price } else { old.price - price };
        if diff * 10_000 > old.price * MAX_JUMP_BPS { panic_with_error!(&env, Error::JumpTooLarge); }
        env.storage().instance().set(&Key::Price, &PriceData { price, timestamp: env.ledger().timestamp() });
    }
    pub fn lastprice(env: Env, asset: Asset) -> Option<PriceData> {
        if asset == Asset::Other(Symbol::new(&env, "IDR")) { env.storage().instance().get(&Key::Price) } else { None }
    }
    pub fn decimals(_env: Env) -> u32 { DECIMALS }
    pub fn base(env: Env) -> Asset { Asset::Other(Symbol::new(&env, "USD")) }
}

#[cfg(test)]
mod test {
    use super::*;
    use soroban_sdk::{testutils::{Address as _, Ledger}, Env};
    #[test]
    fn works_and_guards() {
        let env = Env::default();
        env.mock_all_auths();
        env.ledger().set_timestamp(100);
        let u = Address::generate(&env);
        let id = env.register(IdrRateAdapter, (u, 5_424_000_000i128));
        let c = IdrRateAdapterClient::new(&env, &id);
        assert_eq!(c.lastprice(&Asset::Other(Symbol::new(&env, "IDR"))).unwrap().price, 5_424_000_000);
        assert!(c.lastprice(&Asset::Other(Symbol::new(&env, "EUR"))).is_none());
        env.ledger().set_timestamp(200);
        c.set_price(&5_500_000_000);
        assert_eq!(c.lastprice(&Asset::Other(Symbol::new(&env, "IDR"))).unwrap().timestamp, 200);
        assert!(c.try_set_price(&9_000_000_000).is_err());
        assert_eq!(c.decimals(), 14);
    }
}

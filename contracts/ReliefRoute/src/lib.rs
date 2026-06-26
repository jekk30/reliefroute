#![no_std]
//! ReliefRoute
//! Same-day disaster relief disbursement for typhoon-affected farmer households
//! in Iloilo, Philippines. An NGO deposits USDC and registers verified
//! beneficiaries; each beneficiary claims their fixed grant exactly once.
//! Unclaimed funds can be clawed back by the NGO admin after a deadline.

use soroban_sdk::{contract, contracterror, contractimpl, contracttype, token, Address, Env, Map};

#[contracttype]
#[derive(Clone)]
pub enum DataKey {
    Admin,
    PayoutToken,
    /// Grant amount owed to each registered beneficiary.
    Grants,
    /// Whether a beneficiary has already claimed.
    Claimed,
    /// Ledger timestamp after which the admin may claw back unclaimed funds.
    ClaimDeadline,
}

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum Error {
    Unauthorized = 1,
    InvalidAmount = 2,
    NotRegistered = 3,
    AlreadyClaimed = 4,
    DeadlineNotReached = 5,
}

#[contract]
pub struct ReliefRouteContract;

#[contractimpl]
impl ReliefRouteContract {
    /// One-time setup: NGO admin, the USDC token used for grants, and the ledger
    /// timestamp after which unclaimed funds can be clawed back.
    pub fn initialize(env: Env, admin: Address, payout_token: Address, claim_deadline: u64) {
        admin.require_auth();
        env.storage().instance().set(&DataKey::Admin, &admin);
        env.storage().instance().set(&DataKey::PayoutToken, &payout_token);
        env.storage().instance().set(&DataKey::ClaimDeadline, &claim_deadline);
    }

    /// NGO admin deposits USDC into the relief pool held by this contract and
    /// registers a verified household with its fixed grant amount. This is the
    /// on-chain replacement for handing cash to a field officer.
    pub fn register_beneficiary(
        env: Env,
        beneficiary: Address,
        amount: i128,
    ) -> Result<(), Error> {
        let admin: Address = env.storage().instance().get(&DataKey::Admin).unwrap();
        admin.require_auth();

        if amount <= 0 {
            return Err(Error::InvalidAmount);
        }

        let token_id: Address = env.storage().instance().get(&DataKey::PayoutToken).unwrap();
        let token_client = token::Client::new(&env, &token_id);
        token_client.transfer(&admin, &env.current_contract_address(), &amount);

        let mut grants: Map<Address, i128> = env
            .storage()
            .persistent()
            .get(&DataKey::Grants)
            .unwrap_or(Map::new(&env));
        grants.set(beneficiary, amount);
        env.storage().persistent().set(&DataKey::Grants, &grants);

        Ok(())
    }

    /// Beneficiary claims their grant exactly once. This single call is what
    /// turns a multi-day bank transfer (or risky cash run) into an instant,
    /// leak-proof same-day payout.
    pub fn claim_relief(env: Env, beneficiary: Address) -> Result<i128, Error> {
        beneficiary.require_auth();

        let claimed: Map<Address, bool> = env
            .storage()
            .persistent()
            .get(&DataKey::Claimed)
            .unwrap_or(Map::new(&env));
        if claimed.get(beneficiary.clone()).unwrap_or(false) {
            return Err(Error::AlreadyClaimed);
        }

        let grants: Map<Address, i128> = env
            .storage()
            .persistent()
            .get(&DataKey::Grants)
            .unwrap_or(Map::new(&env));
        let amount = grants.get(beneficiary.clone()).ok_or(Error::NotRegistered)?;

        let token_id: Address = env.storage().instance().get(&DataKey::PayoutToken).unwrap();
        let token_client = token::Client::new(&env, &token_id);
        token_client.transfer(&env.current_contract_address(), &beneficiary, &amount);

        let mut claimed_map = claimed;
        claimed_map.set(beneficiary, true);
        env.storage().persistent().set(&DataKey::Claimed, &claimed_map);

        Ok(amount)
    }

    /// Admin claws back an unclaimed beneficiary's grant after the deadline has
    /// passed, so unused relief funds can be redirected to other households.
    pub fn clawback_unclaimed(env: Env, beneficiary: Address) -> Result<i128, Error> {
        let admin: Address = env.storage().instance().get(&DataKey::Admin).unwrap();
        admin.require_auth();

        let deadline: u64 = env.storage().instance().get(&DataKey::ClaimDeadline).unwrap();
        if env.ledger().timestamp() < deadline {
            return Err(Error::DeadlineNotReached);
        }

        let claimed: Map<Address, bool> = env
            .storage()
            .persistent()
            .get(&DataKey::Claimed)
            .unwrap_or(Map::new(&env));
        if claimed.get(beneficiary.clone()).unwrap_or(false) {
            return Err(Error::AlreadyClaimed);
        }

        let mut grants: Map<Address, i128> = env
            .storage()
            .persistent()
            .get(&DataKey::Grants)
            .unwrap_or(Map::new(&env));
        let amount = grants.get(beneficiary.clone()).ok_or(Error::NotRegistered)?;

        let token_id: Address = env.storage().instance().get(&DataKey::PayoutToken).unwrap();
        let token_client = token::Client::new(&env, &token_id);
        token_client.transfer(&env.current_contract_address(), &admin, &amount);

        grants.remove(beneficiary);
        env.storage().persistent().set(&DataKey::Grants, &grants);

        Ok(amount)
    }

    /// Read-only check of whether a beneficiary has already claimed their grant.
    pub fn has_claimed(env: Env, beneficiary: Address) -> bool {
        let claimed: Map<Address, bool> = env
            .storage()
            .persistent()
            .get(&DataKey::Claimed)
            .unwrap_or(Map::new(&env));
        claimed.get(beneficiary).unwrap_or(false)
    }
}

#![cfg(test)]

use super::*;
use soroban_sdk::testutils::{Address as _, Ledger, LedgerInfo};
use soroban_sdk::{token, Env};

fn setup_token(env: &Env, admin: &Address) -> (Address, token::Client<'static>, token::StellarAssetClient<'static>) {
    let contract_address = env.register_stellar_asset_contract(admin.clone());
    let client = token::Client::new(env, &contract_address);
    let asset_client = token::StellarAssetClient::new(env, &contract_address);
    (contract_address, client, asset_client)
}

#[test]
fn test_happy_path_register_and_claim() {
    // Test 1 (Happy path): NGO registers a beneficiary, beneficiary claims,
    // grant lands in their wallet.
    let env = Env::default();
    env.mock_all_auths();

    let admin = Address::generate(&env);
    let household = Address::generate(&env);

    let (token_id, token_client, asset_client) = setup_token(&env, &admin);
    asset_client.mint(&admin, &10_000);

    let contract_id = env.register_contract(None, ReliefRouteContract);
    let client = ReliefRouteContractClient::new(&env, &contract_id);

    client.initialize(&admin, &token_id, &1_000_000u64);
    client.register_beneficiary(&household, &50);
    let claimed_amount = client.claim_relief(&household);

    assert_eq!(claimed_amount, 50);
    assert_eq!(token_client.balance(&household), 50);
}

#[test]
fn test_edge_case_double_claim_fails() {
    // Test 2 (Edge case): a beneficiary cannot claim the same grant twice.
    let env = Env::default();
    env.mock_all_auths();

    let admin = Address::generate(&env);
    let household = Address::generate(&env);

    let (token_id, _token_client, asset_client) = setup_token(&env, &admin);
    asset_client.mint(&admin, &10_000);

    let contract_id = env.register_contract(None, ReliefRouteContract);
    let client = ReliefRouteContractClient::new(&env, &contract_id);

    client.initialize(&admin, &token_id, &1_000_000u64);
    client.register_beneficiary(&household, &50);
    client.claim_relief(&household);

    let result = client.try_claim_relief(&household);
    assert_eq!(result, Err(Ok(Error::AlreadyClaimed)));
}

#[test]
fn test_state_verification_has_claimed_flag() {
    // Test 3 (State verification): storage reflects has_claimed = true only
    // after the claim call, and false beforehand.
    let env = Env::default();
    env.mock_all_auths();

    let admin = Address::generate(&env);
    let household = Address::generate(&env);

    let (token_id, _token_client, asset_client) = setup_token(&env, &admin);
    asset_client.mint(&admin, &10_000);

    let contract_id = env.register_contract(None, ReliefRouteContract);
    let client = ReliefRouteContractClient::new(&env, &contract_id);

    client.initialize(&admin, &token_id, &1_000_000u64);
    client.register_beneficiary(&household, &50);

    assert_eq!(client.has_claimed(&household), false);
    client.claim_relief(&household);
    assert_eq!(client.has_claimed(&household), true);
}

#[test]
fn test_claim_without_registration_fails() {
    // Test 4: an address that was never registered cannot claim relief funds.
    let env = Env::default();
    env.mock_all_auths();

    let admin = Address::generate(&env);
    let outsider = Address::generate(&env);

    let (token_id, _token_client, _asset_client) = setup_token(&env, &admin);

    let contract_id = env.register_contract(None, ReliefRouteContract);
    let client = ReliefRouteContractClient::new(&env, &contract_id);

    client.initialize(&admin, &token_id, &1_000_000u64);

    let result = client.try_claim_relief(&outsider);
    assert_eq!(result, Err(Ok(Error::NotRegistered)));
}

#[test]
fn test_clawback_before_deadline_fails_then_succeeds_after() {
    // Test 5: clawback is rejected before the deadline, then succeeds once the
    // ledger timestamp passes the deadline, returning unclaimed funds to admin.
    let env = Env::default();
    env.mock_all_auths();

    let admin = Address::generate(&env);
    let household = Address::generate(&env);

    let (token_id, token_client, asset_client) = setup_token(&env, &admin);
    asset_client.mint(&admin, &10_000);

    let contract_id = env.register_contract(None, ReliefRouteContract);
    let client = ReliefRouteContractClient::new(&env, &contract_id);

    let deadline: u64 = 100;
    client.initialize(&admin, &token_id, &deadline);
    client.register_beneficiary(&household, &50);

    let too_early = client.try_clawback_unclaimed(&household);
    assert_eq!(too_early, Err(Ok(Error::DeadlineNotReached)));

    env.ledger().set(LedgerInfo {
        timestamp: 200,
        protocol_version: 22,
        sequence_number: 10,
        network_id: Default::default(),
        base_reserve: 10,
        min_temp_entry_ttl: 16,
        min_persistent_entry_ttl: 16,
        max_entry_ttl: 6_312_000,
    });

    let reclaimed = client.clawback_unclaimed(&household);
    assert_eq!(reclaimed, 50);
    assert_eq!(token_client.balance(&admin), 10_000); // minted 10_000, spent 50, reclaimed 50
}

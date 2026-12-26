#[test_only]
module rusty_shop::payment_tests;

use core::request;
use std::unit_test::assert_eq;
use sui::coin;
use sui::test_scenario as ts;
use rusty_shop::payment;

const OWNER: address = @0xA;
const BUYER: address = @0xB;

/// Test coins: the tests charge in one and try paying in the other.
public struct GOLD has drop {}
public struct SILVER has drop {}

#[test]
fun pay_sends_the_coin_to_the_recipient() {
    let mut scenario = ts::begin(BUYER);
    let mut req = request::new_for_testing(
        option::none(),
        vector[payment::payment_requirement<GOLD>(100, OWNER)],
    );
    let coin = coin::mint_for_testing<GOLD>(100, scenario.ctx());
    payment::pay(&mut req, coin, scenario.ctx());
    assert_eq!(req.requires().length(), 0);
    req.destroy();

    scenario.next_tx(OWNER);
    let received = scenario.take_from_address<coin::Coin<GOLD>>(OWNER);
    assert_eq!(received.value(), 100);
    scenario.return_to_sender(received);
    scenario.end();
}

#[test, expected_failure(abort_code = payment::EWrongAmount)]
fun pay_rejects_the_wrong_amount() {
    let mut scenario = ts::begin(BUYER);
    let mut req = request::new_for_testing(
        option::none(),
        vector[payment::payment_requirement<GOLD>(100, OWNER)],
    );
    let coin = coin::mint_for_testing<GOLD>(99, scenario.ctx());
    payment::pay(&mut req, coin, scenario.ctx());
    abort
}

#[test, expected_failure(abort_code = payment::EWrongCoin)]
fun pay_rejects_the_wrong_coin() {
    let mut scenario = ts::begin(BUYER);
    let mut req = request::new_for_testing(
        option::none(),
        vector[payment::payment_requirement<GOLD>(100, OWNER)],
    );
    let coin = coin::mint_for_testing<SILVER>(100, scenario.ctx());
    payment::pay(&mut req, coin, scenario.ctx());
    abort
}

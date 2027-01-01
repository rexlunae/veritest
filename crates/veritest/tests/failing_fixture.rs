use veritest::property;

#[property(cases = 32, seed = 7)]
#[ignore = "manual failing fixture; run with --ignored --nocapture"]
fn manual_failing_fixture(value: u32) {
    assert!(value < 10, "value must stay below 10, got {value}");
}

use house::power::Meter;
use shell::services::Power;

fn after(all: impl IntoIterator<Item = u32>) -> Power {
    let mut meter = Meter::default();
    all.into_iter().map(|mv| meter.read(mv)).last().unwrap()
}

#[test]
fn a_cable_and_a_battery_are_told_apart() {
    assert_eq!(after([4720]), Power::Cable);
    assert_eq!(after([4720, 4180]), Power::Battery(98), "and it's known at once");
    assert_eq!(after([3700, 4720]), Power::Cable);
    assert_eq!((after([2900]), after([3800]), after([4300])), (Power::Battery(0), Power::Battery(60), Power::Battery(100)));
}

#[test]
fn it_never_jumps_about_while_it_runs_down() {
    let mut meter = Meter::default();
    let mut last = 101;
    for i in 0..4000u32 {
        // 1 mV every 5 readings, with the radio pulling on it now and then.
        let mv = 4200 - i / 5 - if i % 7 == 0 { 60 } else { i * 13 % 20 };
        let Power::Battery(left) = meter.read(mv) else { panic!() };
        assert!(left <= last, "{last}, then {left}");
        last = left;
    }
    assert!((5..20).contains(&last), "{last}");
}

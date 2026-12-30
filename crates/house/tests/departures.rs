use house::departures::{Board, PAGE, parse, question};
use house::pages::{Reply, Request};

fn call(line: &str, to: &str, at: &str, cancelled: bool) -> String {
    format!(
        r#"{{"expectedDepartureTime":"2026-12-30T{at}+01:00","cancellation":{cancelled},"destinationDisplay":{{"frontText":"{to}"}},"serviceJourney":{{"line":{{"publicCode":"{line}","presentation":{{"colour":"E60000","textColour":"FFFFFF"}}}}}}}}"#
    )
}

fn answer(calls: &[String]) -> String {
    format!(r#"{{"data":{{"stopPlace":{{"estimatedCalls":[{}]}}}}}}"#, calls.join(","))
}

#[test]
fn each_line_and_direction_is_one_with_its_next_times() {
    let all = parse(&answer(&[
        call("31", "Snar\\u00f8ya", "18:48:31", false),
        call("4", "Vestli", "18:49:00", true),
        call("4", "Vestli", "19:04:00", false),
        call("31", "Grorud", "18:50:00", false),
        call("31", "Snar\\u00f8ya", "18:58:00", false),
        call("FB5", "Oslo lufthavn", "00:02:00", false),
    ]));
    let all = all.unwrap();
    let names: Vec<_> = all.iter().map(|l| (l.line.as_str(), l.to.as_str())).collect();
    assert_eq!(names, [("4", "Vestli"), ("31", "Grorud"), ("31", "Snarøya"), ("FB5", "Oslo lufthavn")]);
    let ms = |h: u32, m: u32, s: u32| Some(((h * 60 + m) * 60 + s) * 1000);
    assert_eq!(all[0].at, [ms(19, 4, 0), None, None], "a cancelled one doesn't leave");
    assert_eq!(all[2].at, [ms(18, 48, 31), ms(18, 58, 0), None]);
    assert_eq!(all[3].at[0], ms(0, 2, 0));
}

#[test]
fn a_stop_nothing_leaves_from_is_not_the_same_as_no_answer() {
    assert_eq!(parse(&answer(&[])), Some(vec![]));
    assert_eq!(parse(r#"{"errors":[{"message":"x"}]}"#), None);
    let plain = r#"[{"expectedDepartureTime":"2026-12-30T12:00:00+01:00","cancellation":false,"destinationDisplay":{"frontText":"Nesodden"},"serviceJourney":{"line":{"publicCode":null,"presentation":{"colour":null,"textColour":null}}}}]"#;
    assert_eq!(parse(&format!(r#"{{"estimatedCalls":{plain}}}"#)).unwrap().len(), 1, "a boat without a number or a color");
}

#[test]
fn a_phone_adds_and_removes_stops() {
    let board = Board::new();
    let ask = |method, body: &str| board.answer(&Request { method, path: PAGE, query: "", body, bytes: body.as_bytes(), from: 0 });
    let page = || match ask("GET", "") {
        Reply::Page(text) => text.into_owned(),
        other => panic!("{other:?}"),
    };
    assert_eq!(ask("POST", "id=NSR%3AStopPlace%3A58366&name=A+%3Cb%3E+stop"), Reply::See(PAGE.into()));
    assert!(page().contains("A &lt;b&gt; stop") && page().contains("value=\"NSR:StopPlace:58366\""));
    for odd in ["id=NSR%3AStopPlace%3A1%22%29&name=x", "id=1&name=x", "id=NSR%3AStopPlace%3A2&name="] {
        ask("POST", odd);
    }
    assert_eq!(page().matches("name=\"remove\"").count(), 1);
    ask("POST", "remove=NSR%3AStopPlace%3A58366");
    assert_eq!(page().matches("name=\"remove\"").count(), 0);
}

#[test]
fn the_question_is_valid_json() {
    let question = question("NSR:StopPlace:58366");
    let asked = house::json::text(&question, "query").unwrap();
    assert!(asked.starts_with("{stopPlace(id:\"NSR:StopPlace:58366\")"));
    assert_eq!(asked.matches('{').count(), asked.matches('}').count());
}

use super::*;
use radium_core::calc::{UnitSystem, show};
use radium_core::numfmt::NumberFormat;

/// Wide enough for every short case.
const WIDE: f64 = 2000.0;

const CASES: [&str; 26] = [
    "σ_max:=F/(A*2{in^2})",
    "σ_max^2+1",
    "",
    "()/()",
    "x^()",
    "()^2",
    "^2",
    "a+_i",
    "2{}",
    "()",
    "((a/b)/c)",
    "((a/b)/c)/d",
    "((a/b)^2)/c",
    "2{(kg*m)/(s^2)}",
    "x^(y^z)",
    "(a/b)^2",
    "2{m}_i^j",
    "√(x+1)",
    "√[3](a/b)",
    "√()+√[]()",
    "∑(i;1;10;i^2)",
    "∫(x;0{m};L;w*x)",
    "∑(;;;)-∫(;;;)",
    "max(a,-3)≥sin(x)",
    "F:=2{kN}={N}",
    "F={}",
];

fn row(text: &str) -> MathRow {
    text.parse().unwrap()
}

fn lay_out(row: &MathRow, outcome: &Outcome, width: f64) -> Result<(Page, MathPositions), String> {
    layout(row, outcome, None, "", width, &Theme::default())
}

fn positions(text: &str, width: f64) -> (MathRow, MathPositions) {
    let row = match text {
        // Not valid as saved text, but possible while editing.
        "^2" => MathRow(vec![MathNode::Script {
            sup: Some(row("2")),
            sub: None,
        }]),
        _ => row(text),
    };
    let (_, positions) = lay_out(&row, &Outcome::Nothing, width).unwrap();
    (row, positions)
}

#[test]
fn mth_01_every_caret_position_is_on_screen_once() {
    for text in CASES {
        let (row, positions) = positions(text, WIDE);
        let found: Vec<_> = positions.stops.iter().map(|s| s.caret.clone()).collect();
        assert_eq!(found, row.carets(), "{text}");
        for stop in &positions.stops {
            let CaretRect { x, top, bottom } = stop.rect;
            assert!(bottom - top > 3.0 && x > 0.0, "{text} {:?}", stop.caret);
        }
    }
}

#[test]
fn mth_01_clicking_a_caret_position_returns_it() {
    for text in CASES {
        let (_, positions) = positions(text, WIDE);
        for Stop { caret, rect } in &positions.stops {
            let y = (rect.top + rect.bottom) / 2.0;
            // Screen positions are rounded, so a tiny error must not matter.
            for error in [-0.01, 0.01] {
                let x = rect.x + error;
                let hit = positions.hit(Point { x, y });
                assert_eq!(hit, *caret, "{text} at {rect:?}");
            }
        }
    }
}

#[test]
fn mth_01_a_click_anywhere_in_an_empty_box_goes_inside() {
    for text in CASES {
        let (row, positions) = positions(text, WIDE);
        for (caret, area) in &positions.boxes {
            assert!(row.at(&caret.path).unwrap().0.is_empty());
            for share in [0.0, 0.5, 0.75, 1.0] {
                let left = area.left + BOX_SIDE;
                let x = left + share * (area.right - BOX_SIDE - left);
                for y in [area.top + 0.5, area.bottom - 0.5] {
                    assert_eq!(positions.hit(Point { x, y }), *caret, "{text} {share}");
                }
            }
        }
    }
}

#[test]
fn mth_01_positions_in_a_part_run_left_to_right() {
    for text in CASES {
        let (_, positions) = positions(text, WIDE);
        for stop in &positions.stops {
            let same_row = |s: &&Stop| s.caret.path == stop.caret.path;
            let places: Vec<f64> = positions
                .stops
                .iter()
                .filter(same_row)
                .map(|s| s.rect.x)
                .collect();
            assert!(places.is_sorted(), "{text} {:?}", stop.caret);
        }
    }
}

#[test]
fn mth_01_up_and_down_cross_the_fraction_bar() {
    let (row, positions) = positions("F/(A*2{in^2})", WIDE);
    // The caret is inside the power of the unit in the denominator.
    let carets = row.carets();
    let deepest = carets.iter().max_by_key(|caret| caret.path.len()).unwrap();
    let x = positions.caret_rect(deepest).unwrap().x;
    let up = positions.vertical(deepest, x, Direction::Up).unwrap();
    assert_eq!(up.path.last().unwrap().part, Part::Num);
    assert_eq!(up.index, 1);
    let down = positions.vertical(&up, x, Direction::Down).unwrap();
    assert_eq!(down.path.last().unwrap().part, Part::Den);
    assert_eq!(positions.vertical(&up, x, Direction::Up), None);
}

#[test]
fn mth_01_up_and_down_move_between_limits() {
    let (_, positions) = positions("∑(i;1;10;i)", WIDE);
    let from = MathCaret {
        path: vec![Step {
            index: 0,
            part: Part::From,
        }],
        index: 0,
    };
    let to = positions.vertical(&from, 0.0, Direction::Up).unwrap();
    assert_eq!(to.path[0].part, Part::To);
    let back = positions.vertical(&to, 0.0, Direction::Down).unwrap();
    assert_eq!(back.path[0].part, Part::From);
}

#[test]
fn edt_02_a_selection_marks_the_nodes_it_covers() {
    let (_, positions) = positions("a+b/c-d", WIDE);
    let area = |nodes| positions.areas(&[], nodes)[0];
    let (all, frac, a) = (area(0..5), area(2..3), area(0..1));
    assert!(a.right < frac.left && frac.right < all.right);
    assert!(frac.top < a.top && frac.bottom > a.bottom);
    assert_eq!((all.top, all.bottom), (frac.top, frac.bottom));
    let num = [Step {
        index: 2,
        part: Part::Num,
    }];
    let b = positions.areas(&num, 0..1)[0];
    assert!(b.bottom < frac.bottom && b.left >= frac.left);
    assert!(positions.areas(&[], 1..1).is_empty());
}

fn value(text: &str) -> Outcome {
    use radium_core::calc::{Evaluator, Lookup};
    use radium_core::math::{Region, parse_region};
    let Ok(Region::Evaluation(expr)) = parse_region(&row(&format!("{text}="))).region else {
        panic!("not an evaluation");
    };
    let mut evaluator = Evaluator {
        lookup: &mut |_: &radium_core::math::Symbol| Ok(Lookup::Unknown),
        locals: Vec::new(),
        depth: 0,
        may_lose: false,
        tick: &|| Ok(()),
    };
    let value = evaluator.value(&expr).unwrap();
    let shown = show(&value, None, UnitSystem::Si, NumberFormat::default());
    Outcome::Value(shown.unwrap())
}

#[test]
fn mth_03_the_result_stands_beside_the_expression() {
    let expression = row("F/A=");
    let width = |outcome: &Outcome| {
        let (page, positions) = lay_out(&expression, outcome, WIDE).unwrap();
        assert_eq!(positions.stops.len(), expression.carets().len());
        (page.frame.width().to_pt(), page.frame.height().to_pt())
    };
    let bare = width(&Outcome::Nothing);
    for text in ["5", "-12.35{kN}", "4e9{W/(m^2*K)}", "1.5e-7{1/s}"] {
        let with_result = width(&value(text));
        assert!(with_result.0 > bare.0 + 3.0, "{text}");
    }
    for outcome in [
        Outcome::Check {
            pass: true,
            work: None,
        },
        Outcome::Check {
            pass: false,
            work: None,
        },
        Outcome::Pending,
    ] {
        assert!(width(&outcome).0 > bare.0 + 3.0);
    }
    // A message goes below, and wraps within the width.
    let message = "The units #do *not* fit. ".repeat(12);
    let (page, _) = lay_out(&expression, &Outcome::Error(message), 480.0).unwrap();
    assert!(page.frame.height().to_pt() > bare.1 + 30.0);
    assert!(page.frame.width().to_pt() < 481.0);
}

#[test]
fn unt_03_the_number_stands_between_the_equals_sign_and_the_unit() {
    let expression = row("F={kN}");
    let result = value("5{N}");
    let inside = MathCaret {
        path: vec![Step {
            index: 2,
            part: Part::Unit,
        }],
        index: 0,
    };
    let place = |outcome: &Outcome| {
        let (page, positions) = lay_out(&expression, outcome, WIDE).unwrap();
        assert_eq!(positions.stops.len(), expression.carets().len());
        for Stop { caret, rect } in &positions.stops {
            let y = (rect.top + rect.bottom) / 2.0;
            assert_eq!(positions.hit(Point { x: rect.x, y }), *caret);
        }
        let x = positions.caret_rect(&inside).unwrap().x;
        (x, page.frame.width().to_pt() - x)
    };
    let (bare, after_bare) = place(&Outcome::Nothing);
    for outcome in [result, Outcome::Pending] {
        let (x, after) = place(&outcome);
        assert!(x > bare + 3.0);
        // Nothing is drawn after the slot, so the unit is not there twice.
        assert!((after - after_bare).abs() < 0.01);
    }
}

#[test]
fn unt_03_a_wide_equation_keeps_the_number_with_its_unit() {
    let long = (0..30).map(|i| format!("alpha*x_{i}")).collect::<Vec<_>>();
    let sum = long.join("+");
    let mut slot_starts_a_line = false;
    for width in (200..480).step_by(20).map(f64::from) {
        let expression = row(&format!("y:={sum}={{MPa}}"));
        let (page, positions) = lay_out(&expression, &value("123.4{MPa}"), width).unwrap();
        // No wider than the same equation with the default unit.
        let plain = row(&format!("y:={sum}="));
        let (plain, _) = lay_out(&plain, &value("123.4{MPa}"), width).unwrap();
        let limit = plain.frame.width().to_pt().max(width);
        assert!(page.frame.width().to_pt() <= limit + 0.01, "{width}");
        assert_eq!(positions.stops.len(), expression.carets().len());
        slot_starts_a_line |= positions.breaks.last() == result_slot(&expression).as_ref();
        for Stop { caret, rect } in &positions.stops {
            let y = (rect.top + rect.bottom) / 2.0;
            assert_eq!(positions.hit(Point { x: rect.x, y }), *caret);
        }
    }
    assert!(
        slot_starts_a_line,
        "no width tried the break before the number"
    );
}

#[test]
fn exp_02_a_wide_equation_breaks_at_operators() {
    let long = (0..30).map(|i| format!("alpha*x_{i}")).collect::<Vec<_>>();
    let text = format!("y:={}=", long.join("+"));
    let expression = row(&text);
    for (width, outcome) in [
        (480.0, Outcome::Nothing),
        (480.0, value("123.4{MPa}")),
        (200.0, value("123.4{MPa}")),
    ] {
        let (page, positions) = lay_out(&expression, &outcome, width).unwrap();
        assert!(page.frame.width().to_pt() <= width + 0.01);
        assert!(positions.breaks.len() >= 2);
        for &at in &positions.breaks {
            let c = expression.0[at].char().unwrap();
            assert!("+*:=".contains(c), "{c}");
        }
        // Every caret is still there, and a click on it still finds it.
        assert_eq!(positions.stops.len(), expression.carets().len());
        for Stop { caret, rect } in &positions.stops {
            let y = (rect.top + rect.bottom) / 2.0;
            assert_eq!(positions.hit(Point { x: rect.x, y }), *caret);
        }
        // Down goes line by line to the last one, and Up comes back.
        let mut at = MathCaret::default();
        for line in 1..=positions.breaks.len() {
            at = positions.vertical(&at, 50.0, Direction::Down).unwrap();
            assert_eq!(positions.line(&at), line);
        }
        assert_eq!(positions.vertical(&at, 50.0, Direction::Down), None);
        let areas = positions.areas(&[], 0..expression.0.len());
        assert_eq!(areas.len(), positions.breaks.len() + 1);
        assert!((areas[1].left - areas[0].left - LATER_LINE_INDENT).abs() < 1.0);
    }
}

#[test]
fn exp_02_lines_do_not_break_inside_a_number_or_definition() {
    let points = |text: &str| break_points(&row(text));
    assert_eq!(points("a:=-b*-c+d="), [1, 5, 8, 10]);
    assert_eq!(points("-a"), [0; 0]);
    assert_eq!(points("a≥-b"), [1]);
    // Each line takes what fits, and one place too far is taken if none fits.
    let edge = |place, x, is_product| Edge {
        place,
        x,
        is_product,
    };
    let edges = |product| {
        [
            edge(1, 60.0, false),
            edge(2, 80.0, product),
            edge(3, 300.0, true),
        ]
    };
    assert_eq!(choose_breaks(&edges(false), 0.0, 310.0, 100.0), [2, 3]);
    assert_eq!(choose_breaks(&edges(false), 0.0, 90.0, 100.0), [0; 0]);
    // A product stays together if that leaves the line at least half full.
    assert_eq!(choose_breaks(&edges(true), 0.0, 150.0, 100.0), [1, 2]);
    assert_eq!(choose_breaks(&edges(true)[1..], 0.0, 150.0, 100.0), [2]);
    assert_eq!(choose_breaks(&[], 0.0, 900.0, 100.0), [0; 0]);
}

#[test]
fn sec_05_the_deepest_expression_lays_out() {
    let nested = |open: &str, close: &str| format!("{}1{}", open.repeat(64), close.repeat(64));
    for text in [nested("(", ")"), nested("√(", ")"), nested("x^(", ")")] {
        let (row, positions) = positions(&text, 480.0);
        assert_eq!(positions.stops.len(), row.carets().len());
    }
}

#[test]
fn sec_01_typst_code_in_a_message_stays_literal() {
    let message = Outcome::Error("#panic() $x$ *a*".into());
    assert!(lay_out(&row("a"), &message, 480.0).is_ok());
}

/// A value with the expression that led to it.
fn with_work(result: &str, work: &str) -> Outcome {
    match value(result) {
        Outcome::Value(shown) => Outcome::Value(Shown {
            work: Some(row(work)),
            ..shown
        }),
        other => panic!("{other:?}"),
    }
}

#[test]
fn mth_10_the_work_stands_between_the_expression_and_the_result() {
    for text in ["σ:=F/A=", "σ:=F/A={MPa}"] {
        let expression = row(text);
        let (plain, _) = lay_out(&expression, &value("5{MPa}"), WIDE).unwrap();
        let outcome = with_work("5{MPa}", "(10{N})/(2{mm^2})");
        let (page, positions) = lay_out(&expression, &outcome, WIDE).unwrap();
        assert!(page.frame.width() > plain.frame.width(), "{text}");
        // On the same line, though the values can be a little taller.
        let taller = page.frame.height() - plain.frame.height();
        assert!(taller.to_pt().abs() < 3.0, "{text}");
        // The caret cannot stand in it.
        assert_eq!(positions.stops.len(), expression.carets().len());
    }
    let check = Outcome::Check {
        pass: true,
        work: Some(row("5{MPa}<250{MPa}")),
    };
    let bare = Outcome::Check {
        pass: true,
        work: None,
    };
    let width = |outcome| lay_out(&row("σ<F"), outcome, WIDE).unwrap().0.frame.width();
    assert!(width(&check) > width(&bare));
}

#[test]
fn mth_10_wide_work_breaks_at_operators() {
    let sum = |name: &str| (0..12).map(|_| name).collect::<Vec<_>>().join("+");
    for text in [
        format!("y:={}=", sum("a*b")),
        format!("y:={}={{MPa}}", sum("a*b")),
    ] {
        let expression = row(&text);
        for width in (200..600).step_by(40).map(f64::from) {
            let outcome = with_work("5{MPa}", &sum("12.5{MPa}*3.25"));
            let (page, positions) = lay_out(&expression, &outcome, width).unwrap();
            assert!(page.frame.width().to_pt() <= width + 0.01, "{width}");
            assert_eq!(positions.stops.len(), expression.carets().len());
            for Stop { caret, rect } in &positions.stops {
                let y = (rect.top + rect.bottom) / 2.0;
                assert_eq!(positions.hit(Point { x: rect.x, y }), *caret, "{width}");
            }
        }
    }
}

#[test]
fn sty_04_the_number_is_at_the_right_edge_and_never_on_the_equation() {
    let width = 400.0;
    let theme = Theme::default();
    let long = "x:=".to_owned() + &"a_1*b_2+".repeat(12) + "c";
    for text in ["", "a:=1", "a:=((x/y)/z)/(w^2)", "√(x/y)≥2", &long] {
        let row = row(text);
        let numbered = |number| layout(&row, &Outcome::Nothing, number, "", width, &theme).unwrap();
        let (page, positions) = numbered(Some("(12)"));
        assert!((page.frame.width().to_pt() - width).abs() < 0.01);
        // The number is drawn last.
        let mut texts = Vec::new();
        visit(&page.frame, &mut |at, item| {
            if let FrameItem::Text(item) = item {
                let left = at.x.to_pt();
                texts.push((left, left + item.width().to_pt(), at.y.to_pt()));
            }
        });
        let (left, right, baseline) = texts.pop().unwrap();
        assert!((right - (width - MARGIN)).abs() < 0.01, "{text}: {right}");
        assert!(
            texts.iter().all(|(_, right, _)| *right <= left - 8.0),
            "{text}"
        );
        let caret = positions.stops[0].rect;
        assert!(caret.top < baseline && baseline < caret.bottom, "{text}");
        if text != long {
            // It moves nothing.
            let (_, plain) = numbered(None);
            assert_eq!(plain.stops[0].rect, caret);
        }
    }
}

#[test]
fn sty_08_the_comment_is_below_the_equation_and_its_message() {
    let width = 300.0;
    let theme = Theme::default();
    let row = row("a:=x/y");
    let long = "Shigley's, Eq. 3-68, #text[*] ".repeat(8);
    for outcome in [Outcome::Nothing, Outcome::Error("no".into())] {
        for number in [None, Some("(3)")] {
            let draw = |comment| layout(&row, &outcome, number, comment, width, &theme).unwrap();
            let (plain, positions) = draw("");
            for comment in ["Eq. 3-68", long.trim()] {
                let (page, same) = draw(comment);
                assert_eq!(same.stops[0].rect, positions.stops[0].rect);
                let mut drawn = Vec::new();
                visit(&page.frame, &mut |at, item| {
                    if let FrameItem::Text(item) = item {
                        drawn.push((at, item.width().to_pt(), item.text.to_string()));
                    }
                });
                let mut before = 0;
                visit(&plain.frame, &mut |_, item| {
                    before += usize::from(matches!(item, FrameItem::Text(_)));
                });
                let ink = plain.frame.height().to_pt() - MARGIN;
                let mut words = String::new();
                for (at, wide, text) in &drawn[before..] {
                    assert!(at.y.to_pt() > ink && at.y < page.frame.height());
                    // A space at the end of a line hangs over the edge.
                    let hanging = if text.ends_with(' ') { 4.0 } else { 0.01 };
                    assert!(at.x.to_pt() + wide <= width - MARGIN + hanging);
                    words.push_str(text);
                }
                let letters = |text: &str| text.replace([' ', '’', '\''], "");
                assert_eq!(letters(&words), letters(comment));
                assert!((page.frame.width().to_pt() - width).abs() < 0.01);
            }
        }
    }
}

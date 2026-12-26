// the css a look is written in has to mean what people expect from css

use super::*;

fn css(source: &str) -> Css {
    let mut css = Css { window: (1000.0, 800.0), ..Css::default() };
    let settings = BTreeMap::from([("covers".to_string(), "round".to_string()), ("glow".to_string(), "false".to_string())]);
    css.load(vec![parse(source)], settings);
    css
}

fn node(tag: &'static str, class: &'static str, states: States, parent: Option<&Rc<Node>>) -> Rc<Node> {
    let key = node_key(tag, class, states, parent.map(|p| &**p));
    Rc::new(Node { tag, class, states, parent: parent.cloned(), key })
}

#[test]
fn the_more_exact_rule_wins_and_ties_go_to_the_later_one() {
    let mut css = css("card:hover { opacity: 0.5 } card { opacity: 1; gap: 4px } card { gap: 6px }");
    assert_eq!(css.compute(&node("card", "", States::HOVER, None)).num(Num::Opacity), Some(0.5));
    assert_eq!(css.compute(&node("card", "", States::NONE, None)).num(Num::Gap), Some(6.0));
}

#[test]
fn parts_inside_parts_and_settings_pick_rules() {
    let mut css = css("rail:hover rail-item.big { width: 9px } rail > rail-item { height: 3px } [covers=round] card { border-radius: 50% } app[glow] card { gap: 1px }");
    let app = node("app", "", States::NONE, None);
    let rail = node("rail", "", States::HOVER, Some(&app));
    let item = css.compute(&node("rail-item", "first big", States::NONE, Some(&rail)));
    assert_eq!((item.num(Num::Width), item.num(Num::Height)), (Some(9.0), Some(3.0)));
    let card = css.compute(&node("card", "", States::NONE, Some(&app)));
    assert_eq!((card.num(Num::Radius), card.num(Num::Gap)), (Some(9999.0), None));
}

#[test]
fn sizes_do_arithmetic_and_variables_go_through() {
    let mut css = css(":root { --gap: 8px; --twice: calc(var(--gap) * 2) } hero { height: clamp(490px, 76vh, 760px); width: calc(100vw - var(--twice) - 4px); padding: 1px 2px; color: var(--gone, #fff8) }");
    let app = node("app", "", States::NONE, None);
    let hero = css.compute(&node("hero", "", States::NONE, Some(&app)));
    assert_eq!(hero.num(Num::Height), Some(608.0));
    assert_eq!(hero.num(Num::Width), Some(980.0));
    assert_eq!((hero.num(Num::PadBottom), hero.num(Num::PadLeft)), (Some(1.0), Some(2.0)));
    assert!((hero.ink(Ink::Text).unwrap().a - 0x88 as f32 / 255.0).abs() < 0.001);
}

#[test]
fn only_writing_goes_down_to_the_parts_inside() {
    let mut css = css("card { color: red; color: #123456; font-size: 20px; opacity: 0.2; gap: 5px }");
    let card = node("card", "", States::NONE, None);
    let title = css.compute(&node("card-title", "", States::NONE, Some(&card)));
    assert_eq!((title.num(Num::FontSize), title.num(Num::Opacity), title.num(Num::Gap)), (Some(20.0), None, None));
    assert_eq!(title.ink(Ink::Text), Some(Color::hex(0x123456)));
}

#[test]
fn small_windows_get_their_own_rules() {
    let source = "rail { width: 80px } @media (max-width: 1100px) and (min-height: 700px) { rail { width: 50px } } @media (min-width: 1100px) { rail { width: 1px } }";
    assert_eq!(css(source).compute(&node("rail", "", States::NONE, None)).num(Num::Width), Some(50.0));
}

#[test]
fn gradients_keep_their_direction_and_spread_their_stops() {
    let mut css = css("rail { background: linear-gradient(to right, #000, rgba(0, 0, 0, 0.5), transparent 80%) }");
    let look = css.compute(&node("rail", "", States::NONE, None));
    let gradient = look.gradient.as_ref().unwrap();
    assert_eq!(gradient.angle, 90.0);
    let places: Vec<f32> = gradient.stops.iter().map(|stop| stop.1).collect();
    assert_eq!(places, [0.0, 0.4, 0.8]);
}

#[test]
fn animations_go_there_and_back() {
    let css = css("@keyframes float { from { transform: translateY(0) } to { transform: translateY(10px); opacity: 0 } } card { animation: float 2s linear infinite alternate }");
    let mut css = css;
    let look = css.compute(&node("card", "", States::NONE, None));
    let animation = look.animation.clone().unwrap();
    let y = |age: f32| css.animated(&look, &animation, age).unwrap();
    assert_eq!(y(1.0).0.num(Num::Y), Some(5.0));
    assert!((y(2.5).0.num(Num::Y).unwrap() - 7.5).abs() < 0.001);
    assert!((y(1.0).0.num(Num::Opacity).unwrap() - 0.5).abs() < 0.001);
    assert!(y(9.0).1, "it never ends");
}

#[test]
fn mistakes_come_back_with_their_line() {
    let source = "/* two\nlines */\ncard {\n  widht: 4px;\n  color: nonsense;\n}\nnothing-here { gap: 1px }\ncard:flying { gap: 1px }\ncard { padding 3px }";
    let complaints = check(source, &BTreeMap::new(), "");
    assert_eq!(complaints.len(), 5, "{complaints:#?}");
    assert!(complaints[0].starts_with("line 4: widht"));
    assert!(complaints[1].starts_with("line 5:"));
    assert!(complaints[2].contains("nothing-here") && complaints[3].contains(":flying") && complaints[4].contains("colon"));
}

#[test]
fn broken_files_never_panic() {
    for source in ["{", "}", "card {", "card { width: calc( }", "@media (", "@keyframes x { 50% {", "a:not( { }", "card { width: var(--a) } :root { --a: var(--a) }", "카드 { 색: 빨강 }", "/*"] {
        check(source, &BTreeMap::new(), "");
        css(source).compute(&node("card", "", States::NONE, None));
    }
}

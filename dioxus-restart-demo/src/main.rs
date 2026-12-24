use dioxus::prelude::*;

fn main() {
    dioxus::launch(App);
}

#[component]
fn App() -> Element {
    let mut count = use_signal(|| 0);
    rsx! {
        div {
            style: "font-family: sans-serif; text-align: center; padding-top: 30vh;",
            h1 { style: "font-size: 48px;", "Count: {count}" }
            button {
                style: "font-size: 32px; padding: 16px 32px;",
                onclick: move |_| count += 1,
                "Add one"
            }
        }
    }
}

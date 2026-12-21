fn main() {
    let doc = cashflow_api::openapi::openapi();
    println!(
        "{}",
        doc.to_pretty_json().expect("OpenAPI document serializes")
    );
}

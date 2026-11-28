#!/usr/bin/env rbang
//DESCRIPTION greet with json output, helper in a second file
//DEPS anyhow:1 serde_json:1
//SOURCES greet.rs

mod greet;

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    println!("{}", serde_json::json!({ "hello": greet::who(&args) }));
    Ok(())
}

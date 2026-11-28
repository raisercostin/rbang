//DEPS anyhow:1

pub fn who(args: &[String]) -> String {
    if args.is_empty() { "rbang".into() } else { args.join(" ") }
}

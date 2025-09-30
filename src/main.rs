pub mod channel;
pub mod error;
pub mod game_semantics;
pub mod parser;
pub mod runtime;
pub mod syntax;

fn main() {
    use crate::{
        parser::parse_program,
        runtime::{Runtime, TypeChecker},
    };

    let src = r#"
        new C : select { L: end | R: end } .
        new D : offer  { L: end | R: end } .
        link C, D; ( select C, R; end || offer D { L => end | R => end } )
    "#;

    match parse_program(src) {
        Ok(term) => {
            let mut tc = TypeChecker::new();
            if let Err(e) = tc.session(&term) {
                eprintln!("Type error: {e}");
                return;
            }

            let mut rt = Runtime::new();
            match rt.run(term) {
                Ok(_) => println!("{}", rt.arena_dot()),
                Err(e) => eprintln!("Runtime error: {e}"),
            }
        }
        Err(e) => eprintln!("Parse error: {e}"),
    }
}

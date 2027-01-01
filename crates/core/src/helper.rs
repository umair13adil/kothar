//! The app's own executable doubles as small helpers, so nothing extra has
//! to be shipped: `guard` (see `process`), `file-tools` (see `tools`),
//! `read-document` (see `documents`) and `acp` (see `own_agent`).

pub fn run_if_helper() {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    let Some(first) = args.first().and_then(|a| a.to_str()) else {
        return;
    };
    let code = match first {
        #[cfg(unix)]
        "guard" => crate::process::guard_main(&args[1..]),
        "file-tools" => match (args.get(1), args.get(2)) {
            (Some(reach), Some(approvals)) => match crate::tools::serve_stdio(reach.as_ref(), approvals.as_ref()) {
                Ok(()) => 0,
                Err(e) => {
                    eprintln!("file-tools: {e:#}");
                    1
                }
            },
            _ => 2,
        },
        #[cfg(unix)]
        "acp" => match crate::own_agent::main() {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("agent: {e:#}");
                1
            }
        },
        "read-document" => match args.get(1) {
            Some(path) => crate::documents::helper_main(path.as_ref()),
            None => 2,
        },
        _ => return,
    };
    std::process::exit(code);
}

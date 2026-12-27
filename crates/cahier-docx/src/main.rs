//! `cahier-docx <entrée.docx> <sortie.dpr>` : importe un document Word et affiche le rapport.

use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    let [input, output] = args.as_slice() else {
        eprintln!("usage : cahier-docx <entrée.docx> <sortie.dpr>");
        return ExitCode::from(2);
    };
    let (input, output) = (Path::new(input), Path::new(output));
    let result = cahier_docx::open(input).and_then(|(doc, report)| {
        if let Some(dir) = output.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        cahier_core::format::save(&doc, output).map_err(|e| e.to_string())?;
        Ok(report)
    });
    match result {
        Ok(report) => {
            print!("{report}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("import impossible : {e}");
            ExitCode::FAILURE
        }
    }
}

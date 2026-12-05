use std::process::ExitCode;

use clap::Parser;
use screepy::cli::{self, Action, Cli};
use screepy::ipc::{self, Invocation};

fn main() -> ExitCode {
    let cli = Cli::parse();
    let action = cli::action(&cli);
    if let Ok(action) = &action {
        screepy::hint::maybe_show(action);
    }
    if matches!(
        action,
        Ok(Action::Run(Invocation::Daemon | Invocation::Send(_)))
    ) && let Err(e) = screepy::files::ensure_runtime_dir()
    {
        eprintln!("screepy: {e:#}");
        return ExitCode::FAILURE;
    }
    match action {
        Ok(Action::Run(Invocation::Daemon)) => {
            if screepy::app::run_daemon() == gtk4::glib::ExitCode::SUCCESS {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Ok(Action::Run(Invocation::Send(cmd))) => match ipc::send(&cmd) {
            Ok(reply) if reply.ok => ExitCode::SUCCESS,
            Ok(reply) => {
                eprintln!("screepy: {}", reply.error);
                ExitCode::FAILURE
            }
            Err(e) => {
                eprintln!("screepy: {e:#}");
                ExitCode::FAILURE
            }
        },
        Ok(Action::Run(Invocation::Help)) => {
            let _ = cli::command().print_help();
            ExitCode::SUCCESS
        }
        Ok(Action::Completions(shell)) => {
            cli::completions(shell, &mut std::io::stdout().lock());
            ExitCode::SUCCESS
        }
        Ok(Action::Setup(choice)) => {
            print!("{}", screepy::setup::run(choice));
            ExitCode::SUCCESS
        }
        Ok(Action::ServeClipboard { mime, sensitive }) => {
            let mut data = Vec::new();
            if let Err(e) = std::io::Read::read_to_end(&mut std::io::stdin(), &mut data) {
                eprintln!("screepy: {e}");
                return ExitCode::FAILURE;
            }
            match screepy::clipboard::serve(data, &mime, sensitive) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("screepy: {e:#}");
                    ExitCode::FAILURE
                }
            }
        }
        Ok(Action::Manpage(dir)) => match cli::manpages(dir.as_deref()) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("screepy: {e:#}");
                ExitCode::FAILURE
            }
        },
        Err(e) => {
            eprintln!("screepy: {e}\nRun `screepy --help` for the list of commands.");
            ExitCode::from(2)
        }
    }
}

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match screepy::ipc::parse_args(&args) {
        Ok(screepy::ipc::Invocation::Daemon) => {
            if screepy::app::run_daemon() == gtk4::glib::ExitCode::SUCCESS {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Ok(screepy::ipc::Invocation::Send(cmd)) => match screepy::ipc::send(&cmd) {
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
        Ok(screepy::ipc::Invocation::Help) => {
            eprintln!("{}", screepy::ipc::USAGE);
            ExitCode::from(64)
        }
        Err(e) => {
            eprintln!("screepy: {e}\n{}", screepy::ipc::USAGE);
            ExitCode::from(64)
        }
    }
}

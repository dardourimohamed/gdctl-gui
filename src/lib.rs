//! gdctl-gui: a display manager for the GNOME compositor.
//!
//! The pure model in [`model`] describes what the compositor can be told to do;
//! [`backend`] moves that configuration in and out of a running session;
//! [`ui`] shows it. Nothing in `model` or `profiles` touches GTK, which is what
//! lets the whole rules engine be tested without a display server.

pub mod backend;
pub mod model;
pub mod profiles;
pub mod ui;

use backend::{Backend, BackendError, MutterBackend};
use model::draft::{Draft, Method};
use std::io::Write;
use std::process::ExitCode;

const VERSION: &str = env!("CARGO_PKG_VERSION");

const HELP: &str = "\
gdctl-gui — display settings for the GNOME compositor, driving gdctl

Usage:
  gdctl-gui                 open the window
  gdctl-gui --print-current print the configuration in use, like gdctl show
  gdctl-gui --print-command print the gdctl command for the configuration in use
  gdctl-gui --verify        ask the compositor whether the current configuration
                            would be accepted, and exit
  gdctl-gui --screenshot P  draw the window once, write it to path P, and exit
  gdctl-gui --help          show this text
  gdctl-gui --version       show the version

Exit codes: 0 success, 1 the compositor rejected the configuration, 2 no
compositor to talk to, 3 gdctl is not installed.

Environment:
  GDCTL_GUI_GDCTL           path to gdctl (default: gdctl from PATH)

The window needs a GNOME session whose compositor implements
org.gnome.Mutter.DisplayConfig (mutter 51 or newer), because that is where
gdctl reads and writes the display configuration.";

pub fn run() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let help = args.iter().any(|a| a == "--help" || a == "-h");
    if help {
        println!("{HELP}");
        return ExitCode::SUCCESS;
    }
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("gdctl-gui {VERSION}");
        return ExitCode::SUCCESS;
    }
    let print_current = args.iter().any(|a| a == "--print-current");
    let print_command = args.iter().any(|a| a == "--print-command");
    let verify = args.iter().any(|a| a == "--verify");
    let screenshot = args
        .iter()
        .position(|a| a == "--screenshot")
        .and_then(|at| args.get(at + 1))
        .cloned();

    let backend = match MutterBackend::open() {
        Ok(backend) => backend,
        Err(e) => {
            eprintln!("gdctl-gui: {e}");
            return ExitCode::from(2);
        }
    };
    let state = match backend.state() {
        Ok(state) => state,
        Err(e) => {
            eprintln!("gdctl-gui: {e}");
            return ExitCode::from(2);
        }
    };

    if print_current {
        println!("{}", state.summary());
        return ExitCode::SUCCESS;
    }
    if print_command {
        let draft = Draft::from_state(&state);
        println!("{}", draft.command_line(&state, Method::Persistent));
        return ExitCode::SUCCESS;
    }
    if verify {
        let draft = Draft::from_state(&state);
        return match backend.apply(&draft, &state, Method::Verify) {
            Ok(()) => {
                println!("The compositor accepts the configuration in use.");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("gdctl-gui: {e}");
                match e {
                    BackendError::NoGdctl(_) => ExitCode::from(3),
                    _ => ExitCode::from(1),
                }
            }
        };
    }

    let settings = profiles::load_settings();
    let code = ui::app::run(settings, backend, screenshot);
    let _ = std::io::stdout().flush();
    ExitCode::from(code as u8)
}

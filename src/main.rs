mod add;
mod app;
mod cli;
mod config;
mod theme;
mod edit;
mod executor;
mod fuzzy;
mod metadata;
mod path_complete;
mod usage;
mod win_argv;

use anyhow::Result;
use clap::Parser;

use cli::Cli;

fn main() -> Result<()> {
    let cli = Cli::parse();
    let theme_override = cli.theme.clone();
    if cli::run_command(cli)? {
        return Ok(());
    }
    let mut app = app::App::new(theme_override.as_deref())?;
    app.run()
}
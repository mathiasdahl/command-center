use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};

use crate::add::{CreateOptions, create_and_save, persist_favorite, resolve_shortcut_path};
use crate::executor::open_favorites_in_editor;
use crate::config::{
    Favorite, FavoriteKind, favorites_path, load_favorites, set_favorite_label,
};
#[derive(Parser)]
#[command(name = "command-center", about = "Personal command center", version)]
pub struct Cli {
    /// UI color theme (`dark`, `light`, `dracula`, `gruvbox`, `retro-orange`, `retro-green`; overrides settings.toml)
    #[arg(long, global = true)]
    pub theme: Option<String>,

    #[command(subcommand)]
    pub command: Option<Commands>,
}

#[derive(Subcommand)]
pub enum Commands {
    /// Add a favorite (folder, program, or URL)
    Add {
        #[command(subcommand)]
        item: AddItem,
    },
    /// List configured favorites
    List,
    /// Print path to favorites.toml
    #[command(name = "config-path")]
    ConfigPath,
    /// Open favorites.toml in Notepad (Windows) or the default editor
    #[command(name = "edit-config")]
    EditConfig,
    /// Rename a favorite display label (id is unchanged)
    Rename {
        /// Favorite id from `list` (not the display label)
        id: String,
        #[arg(short, long)]
        label: String,
    },
}

#[derive(Subcommand)]
pub enum AddItem {
    /// Add a folder favorite
    Folder {
        path: PathBuf,
        #[arg(short, long)]
        label: Option<String>,
        #[arg(short, long)]
        description: Option<String>,
        #[arg(short, long)]
        keywords: Vec<String>,
    },
    /// Add a Windows shortcut favorite (`.lnk` launched as-is; for Store / UWP apps)
    Shortcut {
        path: PathBuf,
        #[arg(short, long)]
        label: Option<String>,
        #[arg(short, long)]
        description: Option<String>,
        #[arg(short, long)]
        keywords: Vec<String>,
    },
    /// Add a program favorite
    Program {
        path: PathBuf,
        #[arg(short, long)]
        label: Option<String>,
        #[arg(short, long)]
        description: Option<String>,
        #[arg(long)]
        args: Vec<String>,
        #[arg(long)]
        cwd: Option<PathBuf>,
        #[arg(short, long)]
        keywords: Vec<String>,
    },
    /// Add a URL favorite (fetches page description unless disabled)
    Url {
        url: String,
        #[arg(short, long)]
        label: Option<String>,
        #[arg(short, long)]
        description: Option<String>,
        #[arg(long)]
        no_fetch: bool,
        #[arg(short, long)]
        keywords: Vec<String>,
    },
}

pub fn run_command(cli: Cli) -> Result<bool> {
    let Some(command) = cli.command else {
        return Ok(false);
    };

    match command {
        Commands::List => cmd_list()?,
        Commands::ConfigPath => {
            println!("{}", favorites_path()?.display());
        }
        Commands::EditConfig => {
            println!("{}", open_favorites_in_editor()?);
        }
        Commands::Rename { id, label } => {
            set_favorite_label(&id, &label)?;
            println!("Renamed [{id}] → {label:?}");
        }
        Commands::Add { item } => match item {
            AddItem::Folder {
                path,
                label,
                description,
                keywords,
            } => {
                let path = path
                    .canonicalize()
                    .with_context(|| format!("folder {:?}", path))?;
                if !path.is_dir() {
                    bail!("not a directory: {}", path.display());
                }
                let mut favorite = create_and_save(
                    &path.display().to_string(),
                    CreateOptions {
                        label,
                        description,
                        fetch_url_meta: false,
                    },
                )?;
                if !keywords.is_empty() {
                    favorite.keywords = keywords;
                    update_favorite_keywords(&favorite)?;
                }
                print_added(&favorite);
            }
            AddItem::Shortcut {
                path,
                label,
                description,
                keywords,
            } => {
                let path = resolve_shortcut_path(&path.display().to_string())?;
                let label = label.unwrap_or_else(|| default_label_from_path(&path));
                let mut favorite = Favorite {
                    id: String::new(),
                    label,
                    description,
                    kind: FavoriteKind::Shortcut { path },
                    keywords,
                };
                persist_favorite(&mut favorite)?;
                print_added(&favorite);
            }
            AddItem::Program {
                path,
                label,
                description,
                args,
                cwd,
                keywords,
            } => {
                let path = path
                    .canonicalize()
                    .with_context(|| format!("program {:?}", path))?;
                let label = label.unwrap_or_else(|| default_label_from_path(&path));
                let mut favorite = Favorite {
                    id: String::new(),
                    label,
                    description,
                    kind: FavoriteKind::Program { path, args, cwd },
                    keywords,
                };
                persist_favorite(&mut favorite)?;
                print_added(&favorite);
            }
            AddItem::Url {
                url,
                label,
                description,
                no_fetch,
                keywords,
            } => {
                if !no_fetch && description.is_none() {
                    eprintln!("Fetching page description for {url}…");
                }
                let mut favorite = create_and_save(
                    &url,
                    CreateOptions {
                        label,
                        description,
                        fetch_url_meta: !no_fetch,
                    },
                )?;
                if !keywords.is_empty() {
                    favorite.keywords = keywords;
                    update_favorite_keywords(&favorite)?;
                }
                print_added(&favorite);
            }
        },
    }
    Ok(true)
}

fn update_favorite_keywords(favorite: &Favorite) -> Result<()> {
    let path = favorites_path()?;
    let mut file = load_favorites()?;
    let Some(slot) = file.favorites.iter_mut().find(|f| f.id == favorite.id) else {
        return Ok(());
    };
    slot.keywords = favorite.keywords.clone();
    crate::config::save_favorites(&path, &file)
}

fn print_added(favorite: &Favorite) {
    println!("Added favorite {:?} ({})", favorite.label, favorite.id);
    if let Some(desc) = &favorite.description {
        println!("  {desc}");
    }
}

fn cmd_list() -> Result<()> {
    let file = load_favorites()?;
    if file.favorites.is_empty() {
        println!("No favorites yet. Try: command-center add url https://example.com");
        return Ok(());
    }
    for fav in &file.favorites {
        println!("{} [{}]", fav.label, fav.id);
        println!("  {}", fav.subtitle());
        if let Some(desc) = &fav.description {
            println!("  {desc}");
        }
    }
    Ok(())
}

fn default_label_from_path(path: &PathBuf) -> String {
    path.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Favorite")
        .to_string()
}
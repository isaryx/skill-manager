use std::env;
use std::path::{Path, PathBuf};

use crate::adapters::{
    confirm_agent_skills_dirs_if_nonempty, interactive_select_agents,
    interactive_select_store_location, SetupLevel,
};
use crate::cli::{unique_agent_ids, Agent};
use crate::config::{
    default_setup, default_store_root, expand_tilde, project_setup_path, read_app_config,
    try_read_app_config, user_setup_path, write_app_config, write_setup,
};
use crate::error::SkmError;
use crate::progress::{self, display_path};
use crate::setup::set_setup_agents;
use crate::store::{inspect_store_path, StoreState};

pub fn run_init(
    cli_store: Option<&Path>,
    agents: &[Agent],
    force: bool,
    accept_existing_skills: bool,
    user: bool,
) -> Result<(), SkmError> {
    let cwd = env::current_dir()?;
    let level = if user {
        SetupLevel::User
    } else {
        SetupLevel::Project
    };
    let setup_path = if user {
        user_setup_path()?
    } else {
        project_setup_path(&cwd)
    };
    if setup_path.is_file() && !force {
        return Err(SkmError::SetupExists(setup_path));
    }

    let agents = resolve_init_agents(agents, level, &cwd)?;
    let (store_path, from_interactive_pick) = resolve_store_location(cli_store)?;

    progress::step(format!(
        "validating skills directories for {}",
        agents.join(", ")
    ));
    confirm_agent_skills_dirs_if_nonempty(&agents, level, &cwd, accept_existing_skills)?;

    let store_state =
        inspect_store_path(&store_path).map_err(|e| e.op("inspecting skill store"))?;
    match &store_state {
        StoreState::Absent => {
            progress::step(format!(
                "creating skill store at {}",
                display_path(&store_path)
            ));
        }
        StoreState::Valid => {
            progress::step(format!(
                "using skill store at {}",
                display_path(&store_path)
            ));
        }
        StoreState::Invalid(_) => {
            progress::step(format!(
                "validating skill store at {}",
                display_path(&store_path)
            ));
        }
    }

    let store = match store_state {
        StoreState::Absent => {
            std::fs::create_dir_all(&store_path)?;
            let store = crate::store::StorePaths::new(store_path.clone());
            crate::store::init_store_layout(&store)?;
            store
        }
        StoreState::Valid => crate::store::StorePaths::new(store_path.clone()),
        StoreState::Invalid(message) => {
            return Err(SkmError::InvalidStore {
                path: store_path,
                message,
            })
            .map_err(|e| e.op("preparing skill store"));
        }
    };

    if should_write_app_config(cli_store.is_some() || from_interactive_pick)? {
        progress::step("saving store config");
        write_app_config(store.root())?;
    }

    progress::step(format!("writing {}", display_path(&setup_path)));
    let setup = if setup_path.is_file() && force {
        match crate::config::read_setup_raw(&setup_path) {
            Ok(mut existing) => {
                set_setup_agents(&mut existing, &agents)?;
                existing
            }
            Err(_) => default_setup(&agents),
        }
    } else {
        default_setup(&agents)
    };
    write_setup(&setup_path, &setup).map_err(|e| e.op("writing config file"))?;

    Ok(())
}

fn resolve_store_location(cli_store: Option<&Path>) -> Result<(PathBuf, bool), SkmError> {
    if let Some(path) = cli_store {
        return Ok((expand_tilde(path), false));
    }

    if let Ok(env) = std::env::var("SKM_STORE") {
        if !env.is_empty() {
            return Ok((expand_tilde(Path::new(&env)), false));
        }
    }

    if let Some(config) = try_read_app_config()? {
        return Ok((expand_tilde(&config.store.path), false));
    }

    Ok((
        interactive_select_store_location(&default_store_root()?)?,
        true,
    ))
}

fn should_write_app_config(explicit: bool) -> Result<bool, SkmError> {
    if explicit {
        return Ok(true);
    }
    match read_app_config() {
        Ok(_) => Ok(false),
        Err(SkmError::AppConfigNotFound(_)) => Ok(true),
        Err(err) => Err(err),
    }
}

/// The agents to place into: whatever `--agent` named, or an interactive pick.
///
/// `--agent` repeats, so duplicates are dropped here rather than written to the config.
fn resolve_init_agents(
    agents: &[Agent],
    level: SetupLevel,
    cwd: &Path,
) -> Result<Vec<String>, SkmError> {
    if agents.is_empty() {
        return interactive_select_agents(&[], level, cwd);
    }

    unique_agent_ids(agents)
}

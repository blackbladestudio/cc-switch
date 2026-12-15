//! Register the Windows bundle in the ordinary Skills inventory. The user's
//! .agents copy is a Codex deployment, not the master (even in unified mode).
use super::*;

#[path = "../../../../tools/image2/src/install.rs"]
pub(super) mod bundle;

const DIR: &str = "image2";
const ID: &str = "local:image2";
const NAME: &str = "BlackBlade ImageGen";
pub(super) const OPT_OUT: &str = "blackblade_image2_uninstalled";

pub(super) fn source() -> PathBuf {
    get_app_config_dir().join("skills").join(DIR)
}

pub(super) fn managed(directory: &str) -> bool {
    directory == DIR && bundle::owned(&source())
}

pub(super) fn is_bundle(skill: &InstalledSkill) -> bool {
    skill.id == ID && skill.directory == DIR && skill.name == NAME && skill.repo_owner.is_none()
}

fn agents_copy() -> PathBuf {
    crate::config::get_home_dir().join(".agents/skills/image2")
}

#[cfg(any(test, all(windows, bundled_image2)))]
pub(crate) fn provision(db: &Database, exe: &[u8]) -> Result<()> {
    let _guard = skill_state_write_guard();
    let src = source();
    let live = agents_copy();
    anyhow::ensure!(
        src.is_absolute() && live.is_absolute(),
        "Missing user directory"
    );
    let skills = db.get_all_installed_skills()?;
    let existing = skills.get(ID);
    if skills
        .values()
        .any(|s| s.directory.eq_ignore_ascii_case(DIR) && s.id != ID)
    {
        return Ok(());
    }
    if let Some(skill) = existing {
        // Only adopt a manual import of our own 4.0.54 bundle.
        if skill.directory != DIR
            || skill.repo_owner.is_some()
            || (!is_bundle(skill) && !bundle::owned(&src) && !bundle::owned(&live))
        {
            return Ok(());
        }
    } else if db.get_setting(OPT_OUT)?.as_deref() == Some("true") && !bundle::owned(&live) {
        return Ok(());
    }
    for path in [&src, &live] {
        if (path.try_exists()? || path.is_symlink()) && !bundle::owned(path) {
            anyhow::bail!(
                "Refusing to overwrite another image2 skill at {}",
                path.display()
            );
        }
    }
    // A manual 4.0.54 import may have also projected a link/copy into
    // Codex's own directory. Retire only a proven duplicate while the
    // original .agents deployment is still present, before refreshing files.
    if existing.is_some_and(|s| !is_bundle(s)) && bundle::owned(&live) {
        let previous = if bundle::owned(&src) { &src } else { &live };
        let duplicate = SkillService::get_app_skills_dir(&AppType::Codex)?.join(DIR);
        if duplicate != *previous
            && duplicate != live
            && (duplicate.is_symlink() || bundle::owned(&duplicate))
            && (duplicate.is_symlink() || !SkillService::paths_alias(previous, &duplicate))
        {
            SkillService::remove_verified_pi_destination(
                previous,
                &duplicate,
                DIR,
                &AppType::Codex,
            )?;
        }
    }
    let mut skill = existing.cloned().unwrap_or_else(|| InstalledSkill {
        id: ID.into(),
        directory: DIR.into(),
        name: NAME.into(),
        description: None,
        repo_host: None,
        repo_owner: None,
        repo_name: None,
        repo_branch: None,
        readme_url: None,
        apps: SkillApps::only(&AppType::Codex),
        installed_at: Utc::now().timestamp(),
        updated_at: 0,
        content_hash: None,
    });
    bundle::install_at(src.clone(), exe)?;
    let hash = SkillService::compute_dir_hash(&src)?;
    let changed = skill.content_hash.as_deref() != Some(hash.as_str()) || !is_bundle(&skill);
    if skill.apps.codex {
        bundle::install_at(live, exe)?;
    } else if bundle::owned(&live) {
        // A 4.0.54 import could leave the original files active even after disable.
        bundle::install_at(live, exe)?;
        remove_deployment(&AppType::Codex, &[])?;
    }
    if changed {
        skill.name = NAME.into();
        skill.description = SkillService::read_skill_name_desc(&src.join("SKILL.md"), DIR).1;
        skill.content_hash = Some(hash);
        if existing.is_some() {
            skill.updated_at = Utc::now().timestamp();
        }
        db.save_skill(&skill)?;
    }
    for app in skill.apps.enabled_apps() {
        if app != AppType::Codex {
            if let Err(err) = deploy(&src, &app) {
                log::warn!("ImageGen refresh failed for {app:?}: {err:#}");
            }
        }
    }
    Ok(())
}

fn destination(app: &AppType) -> Result<PathBuf> {
    if *app == AppType::Codex {
        return Ok(agents_copy());
    }
    let dir = SkillService::get_app_skills_dir(app)?.join(DIR);
    anyhow::ensure!(
        dir != source()
            && dir != agents_copy()
            && (dir.is_symlink()
                || (!SkillService::paths_alias(&dir, &source())
                    && !SkillService::paths_alias(&dir, &agents_copy()))),
        "ImageGen skill locations overlap"
    );
    Ok(dir)
}

pub(super) fn deploy(src: &Path, app: &AppType) -> Result<()> {
    let dest = destination(app)?;
    if dest.is_symlink() && SkillService::paths_alias(&dest, src) {
        return Ok(());
    }
    bundle::install_at(dest, &fs::read(src.join("scripts/image2.exe"))?)?;
    Ok(())
}

pub(super) fn remove_deployment(app: &AppType, preserved: &[PathBuf]) -> Result<()> {
    let dest = destination(app)?;
    if preserved
        .iter()
        .any(|p| SkillService::paths_overlap(&dest, p))
    {
        return Ok(());
    }
    if dest.try_exists()? && !dest.is_symlink() && !bundle::owned(&dest) {
        return Ok(());
    }
    SkillService::remove_verified_pi_destination(&source(), &dest, DIR, app)
}

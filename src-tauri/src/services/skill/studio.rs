//! Register the Windows bundles in the ordinary Skills inventory. The user's
//! .agents copy is a Codex deployment, not the master (even in unified mode).
use super::*;

#[path = "../../../../tools/image2/src/install.rs"]
pub(super) mod bundle;

use bundle::Bundle;
pub(crate) const BUNDLES: [Bundle; 3] = [bundle::IMAGE, bundle::VIDEO, bundle::MODELGEN];

pub(super) fn managed(directory: &str) -> Option<Bundle> {
    BUNDLES
        .into_iter()
        .find(|b| b.dir == directory && b.owned(&b.source()))
}

pub(super) fn registered(skill: &InstalledSkill) -> Option<Bundle> {
    BUNDLES.into_iter().find(|b| b.is_bundle(skill))
}

impl Bundle {
    pub(super) fn source(self) -> PathBuf {
        get_app_config_dir().join("skills").join(self.dir)
    }

    fn is_bundle(self, skill: &InstalledSkill) -> bool {
        skill.id == self.id
            && skill.directory == self.dir
            && skill.name == self.name
            && skill.repo_owner.is_none()
    }

    fn agents_copy(self) -> PathBuf {
        crate::config::get_home_dir()
            .join(".agents/skills")
            .join(self.dir)
    }

    #[cfg(any(test, all(windows, bundled_image2)))]
    pub(crate) fn provision(self, db: &Database, exe: &[u8]) -> Result<()> {
        let _guard = skill_state_write_guard();
        let src = self.source();
        let live = self.agents_copy();
        anyhow::ensure!(
            src.is_absolute() && live.is_absolute(),
            "Missing user directory"
        );
        let skills = db.get_all_installed_skills()?;
        let existing = skills.get(self.id);
        if skills
            .values()
            .any(|s| s.directory.eq_ignore_ascii_case(self.dir) && s.id != self.id)
        {
            return Ok(());
        }
        if let Some(skill) = existing {
            // Only adopt a manual import with our own bundle marker.
            if skill.directory != self.dir
                || skill.repo_owner.is_some()
                || (!self.is_bundle(skill) && !self.owned(&src) && !self.owned(&live))
            {
                return Ok(());
            }
        } else if db.get_setting(self.opt_out)?.as_deref() == Some("true") && !self.owned(&live) {
            return Ok(());
        }
        for path in [&src, &live] {
            if (path.try_exists()? || path.is_symlink()) && !self.owned(path) {
                anyhow::bail!("Refusing to overwrite another skill at {}", path.display());
            }
        }
        // 旧版 ZIP 安装可能只留下主副本和 .codex 投影，先校验来源再清理重复项。
        if existing.is_some_and(|s| !self.is_bundle(s)) && (self.owned(&live) || self.owned(&src)) {
            let previous = if self.owned(&src) { &src } else { &live };
            let duplicate = SkillService::get_app_skills_dir(&AppType::Codex)?.join(self.dir);
            if duplicate != *previous
                && duplicate != live
                && (duplicate.is_symlink() || self.owned(&duplicate))
                && (duplicate.is_symlink() || !SkillService::paths_alias(previous, &duplicate))
            {
                SkillService::remove_verified_pi_destination(
                    previous,
                    &duplicate,
                    self.dir,
                    &AppType::Codex,
                )?;
            }
        }
        let mut skill = existing.cloned().unwrap_or_else(|| InstalledSkill {
            id: self.id.into(),
            directory: self.dir.into(),
            name: self.name.into(),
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
        self.install_at(src.clone(), exe)?;
        let hash = SkillService::compute_dir_hash(&src)?;
        let changed =
            skill.content_hash.as_deref() != Some(hash.as_str()) || !self.is_bundle(&skill);
        if skill.apps.codex {
            self.install_at(live, exe)?;
        } else if self.owned(&live) {
            // A previous import could leave the original files active even after disable.
            self.install_at(live, exe)?;
            self.remove_deployment(&AppType::Codex, &[])?;
        }
        if changed {
            skill.name = self.name.into();
            skill.description =
                SkillService::read_skill_name_desc(&src.join("SKILL.md"), self.dir).1;
            skill.content_hash = Some(hash);
            if existing.is_some() {
                skill.updated_at = Utc::now().timestamp();
            }
            db.save_skill(&skill)?;
        }
        for app in skill.apps.enabled_apps() {
            if app != AppType::Codex {
                if let Err(err) = self.deploy(&src, &app) {
                    log::warn!("{} refresh failed for {app:?}: {err:#}", self.name);
                }
            }
        }
        Ok(())
    }

    fn destination(self, app: &AppType) -> Result<PathBuf> {
        if *app == AppType::Codex {
            return Ok(self.agents_copy());
        }
        let dir = SkillService::get_app_skills_dir(app)?.join(self.dir);
        anyhow::ensure!(
            dir != self.source()
                && dir != self.agents_copy()
                && (dir.is_symlink()
                    || (!SkillService::paths_alias(&dir, &self.source())
                        && !SkillService::paths_alias(&dir, &self.agents_copy()))),
            "Studio skill locations overlap"
        );
        Ok(dir)
    }

    pub(super) fn deploy(self, src: &Path, app: &AppType) -> Result<()> {
        let dest = self.destination(app)?;
        if dest.is_symlink() && SkillService::paths_alias(&dest, src) {
            return Ok(());
        }
        self.install_at(dest, &fs::read(src.join(self.executable))?)?;
        Ok(())
    }

    pub(super) fn remove_deployment(self, app: &AppType, preserved: &[PathBuf]) -> Result<()> {
        let dest = self.destination(app)?;
        if preserved
            .iter()
            .any(|p| SkillService::paths_overlap(&dest, p))
        {
            return Ok(());
        }
        if dest.try_exists()? && !dest.is_symlink() && !self.owned(&dest) {
            return Ok(());
        }
        SkillService::remove_verified_pi_destination(&self.source(), &dest, self.dir, app)
    }
}

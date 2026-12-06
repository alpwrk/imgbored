use std::{
    env, fs,
    net::SocketAddr,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use rand::{distr::Alphanumeric, Rng};

#[derive(Clone, Debug)]
pub struct Config {
    pub bind: SocketAddr,
    pub data_dir: PathBuf,
    pub media_dir: PathBuf,
    pub thumb_dir: PathBuf,
    pub admin_user: String,
    pub admin_password: String,
    pub admin_password_generated: bool,
    pub site_title: String,
    pub site_icon_path: Option<PathBuf>,
    pub max_upload_bytes: usize,
    pub seed_demo: bool,
    pub seed_count: usize,
}

impl Config {
    pub fn from_env() -> Result<Self> {
        let data_dir = PathBuf::from(env::var("DATA_DIR").unwrap_or_else(|_| "data".to_string()));

        let bind = env::var("BIND_ADDR")
            .unwrap_or_else(|_| "127.0.0.1:3000".to_string())
            .parse()
            .context("BIND_ADDR is not a valid socket address")?;

        let admin_user = env::var("ADMIN_USER")
            .ok()
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "admin".to_string());

        let (admin_password, admin_password_generated) = match env::var("ADMIN_PASSWORD")
            .ok()
            .filter(|value| !value.is_empty())
        {
            Some(password) => (password, false),
            None => (load_or_create_password(&data_dir)?, true),
        };

        let site_title = env::var("SITE_TITLE")
            .map(|value| value.trim().to_string())
            .ok()
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "imgbored".to_string());

        let site_icon_path = env::var("SITE_ICON_PATH")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .map(PathBuf::from);

        let max_upload_bytes = env::var("MAX_UPLOAD_MB")
            .ok()
            .and_then(|value| value.parse::<usize>().ok())
            .filter(|value| *value > 0)
            .unwrap_or(50)
            * 1024
            * 1024;

        let seed_demo = !matches!(
            env::var("SEED_DEMO").as_deref(),
            Ok("0") | Ok("false") | Ok("no")
        );

        let seed_count = env::var("SEED_COUNT")
            .ok()
            .and_then(|value| value.parse::<usize>().ok())
            .unwrap_or(100);

        Ok(Self {
            bind,
            media_dir: data_dir.join("media"),
            thumb_dir: data_dir.join("thumbs"),
            data_dir,
            admin_user,
            admin_password,
            admin_password_generated,
            site_title,
            site_icon_path,
            max_upload_bytes,
            seed_demo,
            seed_count,
        })
    }

    pub fn ensure_dirs(&self) -> Result<()> {
        for dir in [&self.data_dir, &self.media_dir, &self.thumb_dir] {
            fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        }
        Ok(())
    }
}

fn load_or_create_password(data_dir: &Path) -> Result<String> {
    let path = data_dir.join("admin_password");
    if let Ok(existing) = fs::read_to_string(&path) {
        let password = existing.trim().to_string();
        if !password.is_empty() {
            tracing::info!("using admin password stored in {}", path.display());
            return Ok(password);
        }
    }

    fs::create_dir_all(data_dir).with_context(|| format!("creating {}", data_dir.display()))?;

    let password: String = rand::rng()
        .sample_iter(&Alphanumeric)
        .take(20)
        .map(char::from)
        .collect();

    fs::write(&path, format!("{password}\n"))
        .with_context(|| format!("writing {}", path.display()))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
    }

    tracing::warn!(
        "generated admin password: {password} (saved to {})",
        path.display()
    );

    Ok(password)
}

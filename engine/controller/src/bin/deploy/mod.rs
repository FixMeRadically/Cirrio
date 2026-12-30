use super::*;

// Keep the same pending/<id>.part protocol as the attested Preview client.
fn recover(dir: &Path, live: &Path) -> Result<()> {
    let journal = dir.join("pending");
    if !journal.try_exists()? {
        return Ok(());
    }
    let id = fs::read_to_string(&journal)?;
    if id.len() != 36
        || !id.bytes().enumerate().all(|(i, b)| {
            if [8, 13, 18, 23].contains(&i) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
    {
        return Err("Повреждён журнал".into());
    }
    let backup = live.with_file_name(format!("CirrioNativePreview.backup-{id}"));
    if backup.try_exists()? {
        regular(&backup)?;
        if live.try_exists()? && dir.join(format!("{id}.part")).try_exists()? {
            regular(live)?;
            fs::rename(
                live,
                live.with_file_name(format!("CirrioNativePreview.stage-{id}")),
            )?;
        }
        if !live.try_exists()? {
            fs::rename(backup, live)?
        }
    }
    if !live.join("cirrio_native.exe").is_file() {
        return Err("Нет предыдущей установки".into());
    }
    fs::remove_file(journal)?;
    Ok(())
}
fn installed_version(old: &Value) -> Value {
    let mut v = old.clone();
    // r1-r3 were identified only by engine and revision, r1 omitted both
    // release counters. Never synthesize missing fields on a remote manifest.
    if v.get("version").is_none()
        && v["files"]["cirrio_native.exe"].is_string()
        && v.get("revision")
            .is_none_or(|r| matches!(r.as_u64(), Some(1..=3)))
    {
        v["version"] = json!("0.3.17");
        if v.get("revision").is_none() {
            v["revision"] = json!(1);
        }
    }
    v
}
fn swap(dir: &Path, live: &Path, stage: &Path, m: &Value) -> Result<()> {
    let id = format!(
        "00000000-0000-0000-{:04x}-{:012x}",
        std::process::id() & 65535,
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)?
            .as_nanos()
            & 0xffffffffffff
    );
    let backup = live.with_file_name(format!("CirrioNativePreview.backup-{id}"));
    let pending = dir.join(format!("{id}.part"));
    let installed = dir.join("installed.json");
    if installed.try_exists()? {
        let old = read(&installed)?;
        if old["version"] != m["version"]
            || old["chromium"] != m["chromium"]
            || old["revision"] != m["revision"]
        {
            if !allows(&installed_version(&old), m)? {
                return Err("Запрещено понижение версии".into());
            }
        }
        atomic(&dir.join("previous.json"), &serde_json::to_vec(&old)?)?;
    }
    atomic(&pending, &serde_json::to_vec(m)?)?;
    let had_live = live.try_exists()?;
    if had_live {
        regular(live)?;
        if !live.join("cirrio_native.exe").is_file()
            || !live.join("cirrio_controller.dll").is_file()
        {
            return Err("Папка не принадлежит Cirrio".into());
        }
        atomic(&dir.join("pending"), id.as_bytes())?;
        if let Err(e) = fs::rename(live, &backup) {
            fs::remove_file(dir.join("pending"))?;
            return Err(e.into());
        }
    }
    if let Err(e) = fs::rename(stage, live) {
        if had_live {
            recover(dir, live)?
        }
        return Err(e.into());
    }
    if let Err(e) = fs::rename(&pending, &installed) {
        fs::rename(live, stage)?;
        if had_live {
            recover(dir, live)?
        }
        return Err(e.into());
    }
    if had_live {
        fs::remove_file(dir.join("pending"))?
    }
    Ok(())
}

pub(super) fn install(base: &Path, stage: &Path, setup: &Path) -> Result<()> {
    let live = base.join(INSTALL);
    let dir = base.join("CirrioNative/Updates");
    if stage.parent() != live.parent()
        || !stage
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|s| s.starts_with("CirrioNativePreview.stage-"))
    {
        return Err("Недопустимый путь установки".into());
    }
    regular(stage)?;
    let _guard = lock(&dir.join("update.lock"))?;
    recover(&dir, &live)?;
    let mut m = read(&env::current_exe()?.with_file_name("payload.json"))?;
    let pin = current()?;
    for k in ["version", "chromium", "revision", "commit"] {
        if m[k] != pin[k] {
            return Err("Несовместимый пакет".into());
        }
    }
    let files = m["files"].as_object().ok_or("Нет списка файлов")?;
    if ![
        "cirrio_native.exe",
        "cirrio_controller.dll",
        "cirrio_update.exe",
    ]
    .iter()
    .all(|f| files.contains_key(*f))
        || !stage.join("RemovePreview.exe").is_file()
        || fs::read_dir(stage)?.count() != files.len() + 1
    {
        return Err("Неполная сборка".into());
    }
    for (name, digest) in files {
        if name.contains(['/', '\\', ':']) || name.starts_with('.') {
            return Err("Неверное имя".into());
        }
        let path = stage.join(name);
        regular(&path)?;
        verify_file(
            File::open(path)?,
            &digest.as_str().ok_or("Нет хеша")?.to_ascii_lowercase(),
        )?;
    }
    m["installer"] = json!(file_hash(File::open(setup)?)?.to_ascii_uppercase());
    let profile = base.join("CirrioNative/Preview/Chromium/Profile.lock");
    let mut attempts = 0;
    let _writer = loop {
        if !profile.try_exists()? {
            break None;
        }
        if let Ok(guard) = lock(&profile) {
            break Some(guard);
        }
        if attempts >= 60 {
            return Err("Закрой Cirrio".into());
        }
        attempts += 1;
        sleep(Duration::from_millis(250));
    };
    swap(&dir, &live, stage, &m)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_without_app_version() {
        let new = current().unwrap();
        let mut old = json!({"chromium":new["chromium"],"files":{"cirrio_native.exe":"hash"}});
        assert!(allows(&installed_version(&old), &new).unwrap());
        old["revision"] = json!(3);
        assert!(allows(&installed_version(&old), &new).unwrap());
        old["revision"] = json!(11);
        assert!(allows(&installed_version(&old), &new).is_err());
    }
    #[test]
    fn real_swap_and_interrupted_recovery() {
        let dir = env::temp_dir().join(format!("cirrio-recovery-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let live = dir.join("CirrioNativePreview");
        let stage = dir.join("next");
        fs::create_dir(&stage).unwrap();
        fs::write(stage.join("cirrio_native.exe"), "first").unwrap();
        fs::write(stage.join("cirrio_controller.dll"), "dll").unwrap();
        let mut old = current().unwrap();
        old["version"] = json!("0.4.5");
        old["revision"] = json!(9);
        swap(&dir, &live, &stage, &old).unwrap();
        fs::create_dir(&stage).unwrap();
        fs::write(stage.join("cirrio_native.exe"), "new").unwrap();
        fs::write(stage.join("cirrio_controller.dll"), "dll").unwrap();
        swap(&dir, &live, &stage, &current().unwrap()).unwrap();
        assert_eq!(
            fs::read_to_string(live.join("cirrio_native.exe")).unwrap(),
            "new"
        );
        let id = "00000000-0000-0000-0000-000000000001";
        fs::write(dir.join("pending"), id).unwrap();
        fs::write(dir.join(format!("{id}.part")), "pending").unwrap();
        fs::rename(&live, dir.join(format!("CirrioNativePreview.backup-{id}"))).unwrap();
        fs::create_dir(&live).unwrap();
        recover(&dir, &live).unwrap();
        assert_eq!(
            fs::read_to_string(live.join("cirrio_native.exe")).unwrap(),
            "new"
        );
        assert!(swap(&dir, &live, &stage, &old).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}

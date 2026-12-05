use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use lx_core::keybinding::migrate_legacy_settings_bindings;
use lx_core::model::config::{
    CURRENT_CONFIG_VERSION, Config, ThemeConfig, sanitize_status_bar_items,
};
use lx_core::model::source::SourceId;

const VERSION_1_DEFAULT_SOURCES: &[SourceId] = &[
    SourceId::Kw,
    SourceId::Kg,
    SourceId::Tx,
    SourceId::Wy,
    SourceId::Mg,
];

/// 接入 B 站之后的默认音源组合，供后续音源迁移判断。
const VERSION_10_DEFAULT_SOURCES: &[SourceId] = &[
    SourceId::Kw,
    SourceId::Kg,
    SourceId::Tx,
    SourceId::Wy,
    SourceId::Mg,
    SourceId::Bili,
];
const VERSION_11_DEFAULT_SOURCES: &[SourceId] = &[
    SourceId::Kw,
    SourceId::Kg,
    SourceId::Tx,
    SourceId::Wy,
    SourceId::Mg,
    SourceId::Bili,
    SourceId::Qianqian,
];
const VERSION_12_DEFAULT_SOURCES: &[SourceId] = &[
    SourceId::Kw,
    SourceId::Kg,
    SourceId::Tx,
    SourceId::Wy,
    SourceId::Mg,
    SourceId::Bili,
    SourceId::Qianqian,
    SourceId::Joox,
];
const VERSION_13_DEFAULT_SOURCES: &[SourceId] = &[
    SourceId::Kw,
    SourceId::Kg,
    SourceId::Tx,
    SourceId::Wy,
    SourceId::Mg,
    SourceId::Bili,
    SourceId::Qianqian,
    SourceId::Joox,
    SourceId::Fivesing,
];
const VERSION_15_DEFAULT_SOURCES: &[SourceId] = &[
    SourceId::Kw,
    SourceId::Kg,
    SourceId::Tx,
    SourceId::Wy,
    SourceId::Mg,
    SourceId::Bili,
    SourceId::Qianqian,
    SourceId::Joox,
    SourceId::Fivesing,
    SourceId::Jamendo,
];

/// 加载配置：优先读用户配置文件，否则用默认值
pub fn load(custom_path: &str) -> anyhow::Result<(Config, PathBuf)> {
    let config_path = resolve_path(custom_path);

    match fs::read_to_string(&config_path) {
        Ok(content) => {
            let mut config: Config = toml::from_str(&content)?;
            if migrate_legacy_config(&mut config) {
                save(&config, &config_path)?;
            }
            // 认不出来的主题色值会在渲染时静默回退，这里集中提示一次，
            // 免得用户以为"改了配置却没生效"。
            crate::theme::warn_unrecognized(&config.theme);
            Ok((config, config_path))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            // 配置文件不存在，写入默认配置
            let config = Config::default();
            let toml_str = toml::to_string_pretty(&config)?;
            if let Some(parent) = config_path.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(&config_path, toml_str)?;
            Ok((config, config_path))
        }
        Err(error) => Err(error.into()),
    }
}

fn migrate_legacy_config(config: &mut Config) -> bool {
    // 主题迁移只对未记录过版本的配置执行：用户若刻意把四色配成旧默认值，
    // 反复执行会把整个主题静默替换成 Mocha。
    let mut changed = if config.version < 1 {
        migrate_legacy_theme(config)
    } else {
        false
    };
    changed |= sanitize_status_bar_items(&mut config.ui.status_bar_items);
    if config.version < 1 {
        if config.source.enabled == [SourceId::Kw] {
            config.source.enabled = VERSION_1_DEFAULT_SOURCES.to_vec();
        }
        config.version = 1;
        changed = true;
    }
    if config.version < 2 {
        if same_sources(&config.source.enabled, VERSION_1_DEFAULT_SOURCES) {
            config.source.enabled.push(SourceId::Bili);
        }
        config.version = 2;
        changed = true;
    }
    if config.version < 3 {
        // 旧版本曾把 local_music.enabled 的默认值保存为 false，导致已经
        // 配置过目录的用户升级后不会自动扫描。只在版本迁移时恢复一次；
        // 版本 3 之后用户主动关闭仍会被保留。
        if !config.local_music.paths.is_empty() && !config.local_music.enabled {
            config.local_music.enabled = true;
        }
        config.version = 3;
        changed = true;
    }
    if config.version < 4 {
        // 通知原先位于 [ui]，迁移到独立的 [notification]，保留用户已有
        // 的开关和停留时间；缺失字段继续使用新的默认值。
        if let Some(enabled) = config.ui.show_notifications {
            config.notification.in_app = enabled;
        }
        if let Some(timeout) = config.ui.notification_timeout {
            config.notification.in_app_timeout = timeout;
        }
        config.ui.show_notifications = None;
        config.ui.notification_timeout = None;
        config.version = 4;
        changed = true;
    }
    if config.version < 5 {
        config.player.history_limit = config.player.history_limit.max(1);
        config.version = 5;
        changed = true;
    }
    if config.version < 6 {
        config.version = 6;
        changed = true;
    }
    if config.version < 7 {
        // 新增播放器控制项均带有 serde(default)，旧配置只需提升版本即可。
        config.version = 7;
        changed = true;
    }
    if config.version < 8 {
        // Fade/EQ/ReplayGain clip fields also have serde defaults; bump the
        // version after deserialization so the next save records the schema.
        config.version = 8;
        changed = true;
    }
    if config.version < 9 {
        migrate_legacy_settings_bindings(&mut config.keybindings);
        config.version = 9;
        changed = true;
    }
    if config.version < 10 {
        // 新增 [download] 下载配置，字段均有 serde 默认值，旧配置提升版本即可。
        config.version = 10;
        changed = true;
    }
    if config.version < 11 {
        if same_sources(&config.source.enabled, VERSION_10_DEFAULT_SOURCES) {
            config.source.enabled.push(SourceId::Qianqian);
        }
        config.version = 11;
        changed = true;
    }
    if config.version < 12 {
        if same_sources(&config.source.enabled, VERSION_11_DEFAULT_SOURCES) {
            config.source.enabled.push(SourceId::Joox);
        }
        config.version = 12;
        changed = true;
    }
    if config.version < 13 {
        if same_sources(&config.source.enabled, VERSION_12_DEFAULT_SOURCES) {
            config.source.enabled.push(SourceId::Fivesing);
        }
        config.version = 13;
        changed = true;
    }
    if config.version < 14 {
        if same_sources(&config.source.enabled, VERSION_13_DEFAULT_SOURCES) {
            config.source.enabled.push(SourceId::Jamendo);
        }
        config.version = 14;
        changed = true;
    }
    if config.version < 15 {
        // Apple Music 只有 30 秒试听，因此不自动加入默认音源。
        config.version = 15;
        changed = true;
    }
    if config.version < 16 {
        if same_sources(&config.source.enabled, VERSION_15_DEFAULT_SOURCES) {
            config.source.enabled.push(SourceId::Soda);
        }
        config.version = 16;
        changed = true;
    }
    if config.version < 17 {
        // 新增 source.js_first、integration.now_playing、
        // integration.listenbrainz_token，字段均有 serde 默认值，旧配置
        // 提升版本即可（js_first=false 保持内置音源先行的默认顺序）。
        config.version = 17;
        changed = true;
    }
    if config.version > CURRENT_CONFIG_VERSION {
        // 用户可能带着更高版本的配置降级运行：只警告不 panic（debug_assert
        // 会在开发构建直接崩溃），字段由 serde default 兜底。
        tracing::warn!(
            "配置文件版本 {} 高于当前支持的 {}，部分新字段将被忽略",
            config.version,
            CURRENT_CONFIG_VERSION
        );
    }
    changed
}

fn same_sources(left: &[SourceId], right: &[SourceId]) -> bool {
    left.len() == right.len() && right.iter().all(|source| left.contains(source))
}

fn migrate_legacy_theme(config: &mut Config) -> bool {
    let theme = &config.theme;
    let uses_original_defaults = theme.accent.eq_ignore_ascii_case("cyan")
        && theme.text.eq_ignore_ascii_case("white")
        && theme.muted.eq_ignore_ascii_case("dark_gray")
        && theme.border.eq_ignore_ascii_case("cyan");
    if uses_original_defaults {
        config.theme = ThemeConfig::default();
    }
    uses_original_defaults
}

/// 获取配置文件路径: ~/.config/voicefox/config.toml
pub fn config_path() -> PathBuf {
    let dir = directories::ProjectDirs::from("", "", "voicefox")
        .map(|project| project.config_dir().to_path_buf())
        .unwrap_or_else(|| dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")));
    dir.join("config.toml")
}

/// 解析命令行给的配置文件路径（空串表示默认路径）。
///
/// 单独公开是为了让启动流程能在 `load` 之前就知道日志该写到哪里：
/// 加载期的告警必须发到已经装好的订阅器上。
pub fn resolve_path(custom_path: &str) -> PathBuf {
    let custom_path = custom_path.trim();
    if custom_path.is_empty() {
        return config_path();
    }
    if let Some(relative) = custom_path.strip_prefix("~/")
        && let Some(home) = dirs::home_dir()
    {
        return home.join(relative);
    }
    PathBuf::from(custom_path)
}

/// 保存配置到文件
pub fn save(config: &Config, path: &std::path::Path) -> anyhow::Result<()> {
    let toml_str = toml::to_string_pretty(config)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    save_atomic(path, toml_str.as_bytes())?;
    Ok(())
}

/// 原子写入配置文件：先写同目录临时文件再 rename。
///
/// 音量、播放模式等操作会高频触发配置保存，直接覆盖可能在进程崩溃或断电时
/// 留下半个配置文件；临时文件 + rename 保证目标文件要么完整要么保持旧内容。
fn save_atomic(path: &std::path::Path, content: &[u8]) -> std::io::Result<()> {
    // 目标是符号链接时（dotfiles 仓库常见：`config.toml -> ~/dotfiles/...`），
    // 临时文件写在链接所在目录、rename 又覆盖链接本身，结果链接被换成普通文件，
    // 链接指向的真身一个字节都没更新，下次同步 dotfiles 就把旧配置带回来。
    // 先解析出真实路径，之后所有操作（临时文件、rename、Windows 的 .old 备份）
    // 都对着真身做，链接保持原样。
    let resolved = resolve_symlink_target(path);
    let path = resolved.as_path();
    let temp_path = path.with_file_name(format!(
        "{}.tmp-{}-{}",
        path.file_name().unwrap_or_default().to_string_lossy(),
        std::process::id(),
        CONFIG_TEMP_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let result = (|| -> std::io::Result<()> {
        fs::write(&temp_path, content)?;
        #[cfg(windows)]
        {
            // Windows 不支持覆盖式 rename：先把旧文件挪走（而非删除），
            // 换名失败时挪回来，保证任何时刻配置文件都存在。
            let old_path = path.with_extension(format!(
                "{}.old-{}",
                path.extension().unwrap_or_default().to_string_lossy(),
                std::process::id()
            ));
            if path.exists() {
                fs::rename(path, &old_path)?;
            }
            match fs::rename(&temp_path, path) {
                Ok(()) => {
                    let _ = fs::remove_file(&old_path);
                    Ok(())
                }
                Err(error) => {
                    let _ = fs::rename(&old_path, path);
                    Err(error)
                }
            }
        }
        #[cfg(not(windows))]
        fs::rename(&temp_path, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp_path);
    }
    result
}

/// 符号链接解析成真实路径；不是链接（或解析失败）就原样返回。
fn resolve_symlink_target(path: &std::path::Path) -> std::path::PathBuf {
    if path.is_symlink() {
        std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
    } else {
        path.to_path_buf()
    }
}

static CONFIG_TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

#[cfg(test)]
mod tests {
    use super::{load, migrate_legacy_config, resolve_path, save_atomic};
    use lx_core::keybinding::Action;
    use lx_core::model::config::{CURRENT_CONFIG_VERSION, Config, StatusBarItem};
    use lx_core::model::source::SourceId;

    /// 启动流程要在 `load` 之前用同一条路径装日志，两次解析必须给同一个答案。
    #[test]
    fn resolving_a_path_matches_what_load_uses() {
        let custom = std::env::temp_dir().join("voicefox-resolve-test/config.toml");
        let custom = custom.to_string_lossy().into_owned();

        assert_eq!(resolve_path(&custom), std::path::PathBuf::from(&custom));
        // 空串走默认路径：必须以 voicefox/config.toml 结尾。
        let default = resolve_path("  ");
        assert!(
            default.ends_with("voicefox/config.toml"),
            "默认配置路径不对: {}",
            default.display()
        );
        // `~/` 展开成 home，而不是当前目录下的 `~`。
        if let Some(home) = dirs::home_dir() {
            let expanded = resolve_path("~/tone.toml");
            assert_eq!(expanded, home.join("tone.toml"));
        }
    }

    #[test]
    fn migrates_the_original_default_theme_to_mocha() {
        let mut config = Config {
            version: 0,
            ..Config::default()
        };
        config.theme.accent = "cyan".into();
        config.theme.text = "white".into();
        config.theme.muted = "dark_gray".into();
        config.theme.border = "cyan".into();

        migrate_legacy_config(&mut config);

        assert_eq!(config.theme.base, "#1e1e2e");
        assert_eq!(config.theme.accent, "#cba6f7");
    }

    #[test]
    fn expands_the_original_kw_only_source_default_once() {
        let mut config = Config {
            version: 0,
            ..Config::default()
        };
        config.source.enabled = vec![SourceId::Kw];

        assert!(migrate_legacy_config(&mut config));
        assert_eq!(config.version, CURRENT_CONFIG_VERSION);
        assert_eq!(config.source.enabled, SourceId::default_enabled());

        config.source.enabled = vec![SourceId::Kw];
        assert!(!migrate_legacy_config(&mut config));
        assert_eq!(config.source.enabled, vec![SourceId::Kw]);
    }

    #[test]
    fn preserves_a_custom_source_selection_during_version_two_migration() {
        let mut config = Config {
            version: 1,
            ..Config::default()
        };
        config.source.enabled = vec![SourceId::Kg, SourceId::Wy];

        assert!(migrate_legacy_config(&mut config));
        assert_eq!(config.version, CURRENT_CONFIG_VERSION);
        assert_eq!(config.source.enabled, vec![SourceId::Kg, SourceId::Wy]);
    }

    #[test]
    fn reenables_existing_local_music_paths_during_version_three_migration() {
        let mut config = Config {
            version: 2,
            ..Config::default()
        };
        config.local_music.paths = vec!["/music".to_string()];
        config.local_music.enabled = false;

        assert!(migrate_legacy_config(&mut config));
        assert_eq!(config.version, CURRENT_CONFIG_VERSION);
        assert!(config.local_music.enabled);
    }

    #[test]
    fn preserves_local_music_disable_after_version_three_migration() {
        let mut config = Config::default();
        config.local_music.paths = vec!["/music".to_string()];
        config.local_music.enabled = false;

        assert!(!migrate_legacy_config(&mut config));
        assert!(!config.local_music.enabled);
    }

    #[test]
    fn migrates_legacy_ui_notification_options() {
        let mut config = Config {
            version: 3,
            ..Config::default()
        };
        config.ui.show_notifications = Some(false);
        config.ui.notification_timeout = Some(9);

        assert!(migrate_legacy_config(&mut config));
        assert_eq!(config.version, CURRENT_CONFIG_VERSION);
        assert!(!config.notification.in_app);
        assert_eq!(config.notification.in_app_timeout, 9);
        assert_eq!(config.ui.show_notifications, None);
        assert_eq!(config.ui.notification_timeout, None);
    }

    #[test]
    fn migrates_history_limit_to_a_positive_value() {
        let mut config = Config {
            version: 4,
            ..Config::default()
        };
        config.player.history_limit = 0;

        assert!(migrate_legacy_config(&mut config));
        assert_eq!(config.version, CURRENT_CONFIG_VERSION);
        assert_eq!(config.player.history_limit, 1);
    }

    #[test]
    fn migrates_version_eight_settings_shortcuts_away_from_tab_numbers() {
        let mut config = Config {
            version: 8,
            ..Config::default()
        };
        let settings = config.keybindings.pages.get_mut("settings").unwrap();
        // 旧版逐行动作的裸数字绑定：动作本身已经删除，迁移只负责把它们清掉。
        settings.insert(Action::SettingsCyclePlaybackSpeed, "1".to_string());
        settings.insert(Action::SettingsCycleBalance, "6".to_string());
        // 仍然存在的导航键被裸数字占用：必须迁回默认（数字键留给侧边栏）。
        settings.insert(Action::ListSelectUp, "8".to_string());

        assert!(migrate_legacy_config(&mut config));
        assert_eq!(config.version, CURRENT_CONFIG_VERSION);
        let settings = config.keybindings.pages.get("settings").unwrap();
        for action in [
            Action::SettingsCyclePlaybackSpeed,
            Action::SettingsCycleBalance,
        ] {
            assert_eq!(
                settings.get(&action).map(String::as_str),
                None,
                "{action:?} 的行内快捷键已经删除，旧绑定必须被清理掉"
            );
        }
        assert_eq!(
            settings.get(&Action::ListSelectUp).map(String::as_str),
            Some("k"),
            "仍在使用的导航键要从裸数字迁回默认"
        );
    }

    #[test]
    fn migration_preserves_status_bar_order_and_removes_duplicates() {
        let mut config = Config::default();
        config.ui.status_bar_items = vec![
            StatusBarItem::Source,
            StatusBarItem::Song,
            StatusBarItem::Source,
        ];

        assert!(migrate_legacy_config(&mut config));
        assert_eq!(
            config.ui.status_bar_items,
            vec![StatusBarItem::Source, StatusBarItem::Song]
        );
    }

    #[test]
    fn loads_partial_config_with_defaults() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "voicefox-partial-config-{}-{}.toml",
            std::process::id(),
            unique
        ));
        std::fs::write(&path, "[player]\nvolume = 42\n").unwrap();

        let (config, _) = load(path.to_str().unwrap()).unwrap();

        assert_eq!(config.player.volume, 42);
        assert_eq!(config.player.engine, "mpv");
        assert!(config.player.remember_playback_state);
        assert_eq!(config.player.history_limit, 100);
        assert_eq!(config.network.timeout, 15);
        assert_eq!(config.version, CURRENT_CONFIG_VERSION);
        assert_eq!(config.source.enabled, SourceId::default_enabled());
        let _ = std::fs::remove_file(path);
    }

    /// `ui.table_columns` 是用户可以手写的：只写半个列条目不能把整份配置
    /// 弄成解析失败，否则 `main` 里的 `?` 会让程序直接起不来。
    #[test]
    fn partial_table_column_entry_does_not_break_the_whole_config() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "voicefox-partial-columns-{}-{}.toml",
            std::process::id(),
            unique
        ));
        std::fs::write(
            &path,
            "[ui.table_columns]\n[[ui.table_columns.queue]]\nkey = \"name\"\n",
        )
        .unwrap();

        let (config, _) = load(path.to_str().unwrap()).unwrap();

        let columns = config.ui.table_columns.get("queue").unwrap();
        assert_eq!(columns.len(), 1);
        assert_eq!(columns[0].key, "name");
        // 缺失字段走 TableColumnConfig::default()
        assert_eq!(columns[0].width, 8);
        assert!(columns[0].visible);
        let _ = std::fs::remove_file(path);
    }

    /// `config.toml` 是符号链接（dotfiles 仓库常见）时，保存必须写到链接的目标，
    /// 链接本身不能被替换成普通文件。
    #[cfg(unix)]
    #[test]
    fn saving_through_a_symlink_keeps_the_link_and_updates_its_target() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "voicefox-symlink-{}-{}",
            std::process::id(),
            unique
        ));
        std::fs::create_dir_all(root.join("dotfiles")).unwrap();
        let target = root.join("dotfiles/config.toml");
        std::fs::write(&target, b"old").unwrap();
        let link = root.join("config.toml");
        std::os::unix::fs::symlink(&target, &link).unwrap();

        save_atomic(&link, b"new").unwrap();

        assert!(
            std::fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink(),
            "链接被覆盖成了普通文件"
        );
        assert_eq!(std::fs::read(&target).unwrap(), b"new");
        assert_eq!(std::fs::read(&link).unwrap(), b"new");
        // 临时文件不能留在链接或目标旁边
        let leftovers: Vec<_> = std::fs::read_dir(&root)
            .unwrap()
            .chain(std::fs::read_dir(root.join("dotfiles")).unwrap())
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.contains(".tmp-"))
            .collect();
        assert!(leftovers.is_empty(), "残留临时文件: {leftovers:?}");
        let _ = std::fs::remove_dir_all(&root);
    }
}

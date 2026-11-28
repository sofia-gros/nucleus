//! gpui のアプリの中で、いまのホストへの窓口を持っておく。

use gpui_kit::{App, Global};

use std::{path::PathBuf, sync::Arc};

use crate::{Client, HostInfo};

struct GlobalClient(Client, Arc<HostInfo>);

impl Global for GlobalClient {}

/// いまのホストへの窓口と、ホストのこと（[`Client::bootstrap`] の答え）を登録する（起動時に 1 回）。
pub fn set_global(client: Client, info: HostInfo, cx: &mut App) {
    cx.set_global(GlobalClient(client, Arc::new(info)));
}

pub trait RemoteExt {
    /// いまのホストへの窓口。
    fn remote(&self) -> Client;
    /// ホストのこと（設定ファイルの場所など）。
    fn host_info(&self) -> Arc<HostInfo>;
    /// ホストのユーザー設定ファイル。
    fn user_settings_path(&self) -> PathBuf {
        crate::unwire(&self.host_info().user_settings)
    }
    /// ホストのデータの置き場の中のファイル。
    fn data_file(&self, name: &str) -> PathBuf {
        crate::unwire(&self.host_info().data_dir).join(name)
    }
}

impl RemoteExt for App {
    fn remote(&self) -> Client {
        self.global::<GlobalClient>().0.clone()
    }

    fn host_info(&self) -> Arc<HostInfo> {
        self.global::<GlobalClient>().1.clone()
    }
}

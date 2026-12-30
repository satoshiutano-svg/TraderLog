//! Background auto-sync worker for the active live MT5 account.
//!
//! One thread per active account: connects, logs in, pulls the account record + full
//! deal history, then keeps the session alive (ping every 25 s) and refreshes every
//! `refresh_secs`. Snapshots are sent to the UI thread through a channel; the egui
//! context is only woken when a message arrives, so an idle app stays at ~0% CPU.

use crate::mt5_live::{self, Endpoint, LiveAccountInfo, LiveDeal, LiveError, LiveSession};
use eframe::egui;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveState {
    Offline,
    Connecting,
    Live,
    Reconnecting,
    AuthFailed,
}

impl LiveState {
    pub fn label(self) -> &'static str {
        match self {
            LiveState::Offline => "Offline",
            LiveState::Connecting => "Connecting",
            LiveState::Live => "Live",
            LiveState::Reconnecting => "Reconnecting",
            LiveState::AuthFailed => "Sign-in failed",
        }
    }
}

#[derive(Clone, Debug)]
pub enum LiveMsg {
    State { state: LiveState, detail: String },
    Snapshot { account: LiveAccountInfo, deals: Vec<LiveDeal>, endpoint: Endpoint },
}

#[derive(Clone, Copy, Debug)]
pub enum LiveCmd {
    SyncNow,
    Stop,
}

pub struct LiveWorker {
    pub rx: Receiver<LiveMsg>,
    cmd_tx: Sender<LiveCmd>,
    stop: Arc<AtomicBool>,
}

impl LiveWorker {
    pub fn spawn(
        server: String,
        login: String,
        password: String,
        ctx: egui::Context,
        refresh_secs: u64,
    ) -> Self {
        let (msg_tx, rx) = mpsc::channel::<LiveMsg>();
        let (cmd_tx, cmd_rx) = mpsc::channel::<LiveCmd>();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = stop.clone();
        let refresh = refresh_secs.max(15);
        let _ = thread::Builder::new()
            .name("traderlog-mt5-live".into())
            .spawn(move || {
                run(
                    server, login, password, ctx, refresh, msg_tx, cmd_rx, stop_bg,
                )
            });
        Self { rx, cmd_tx, stop }
    }

    pub fn request_sync(&self) {
        let _ = self.cmd_tx.send(LiveCmd::SyncNow);
    }
}

impl Drop for LiveWorker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = self.cmd_tx.send(LiveCmd::Stop);
    }
}

fn send(ctx: &egui::Context, tx: &Sender<LiveMsg>, msg: LiveMsg) {
    if tx.send(msg).is_ok() {
        ctx.request_repaint();
    }
}

fn send_state(ctx: &egui::Context, tx: &Sender<LiveMsg>, state: LiveState, detail: &str) {
    send(
        ctx,
        tx,
        LiveMsg::State {
            state,
            detail: detail.to_string(),
        },
    );
}

fn connect_login(
    server: &str,
    login: i64,
    password: &str,
    stop: &AtomicBool,
) -> Result<(LiveSession, Endpoint), LiveError> {
    let endpoint = mt5_live::resolve_server(server)?;
    let mut session = LiveSession::open(&endpoint, stop)?;
    session.login(login, password, &endpoint.host, stop)?;
    Ok((session, endpoint))
}

fn refresh(
    session: &mut LiveSession,
    stop: &AtomicBool,
) -> Result<(LiveAccountInfo, Vec<LiveDeal>), LiveError> {
    session.ping(stop)?;
    let account = session.account_info(stop)?;
    let deals = session.history(0, 0, stop)?;
    Ok((account, deals))
}

fn run(
    server: String,
    login_s: String,
    password: String,
    ctx: egui::Context,
    refresh_secs: u64,
    tx: Sender<LiveMsg>,
    cmd_rx: Receiver<LiveCmd>,
    stop: Arc<AtomicBool>,
) {
    let login: i64 = match login_s.trim().parse::<i64>() {
        Ok(n) if n > 0 => n,
        _ => {
            send_state(
                &ctx,
                &tx,
                LiveState::AuthFailed,
                "Account number must be digits only",
            );
            return;
        }
    };
    let mut session: Option<(LiveSession, Endpoint)> = None;
    let mut ever_connected = false;
    let mut backoff = 1u64;
    let mut retry_at = Instant::now();
    let mut next_refresh = Instant::now();
    let mut last_ping = Instant::now();

    'outer: loop {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        if session.is_none() {
            let now = Instant::now();
            if now < retry_at {
                let wait = retry_at - now;
                if let Ok(cmd) = cmd_rx.recv_timeout(wait) {
                    match cmd {
                        LiveCmd::SyncNow => retry_at = Instant::now(),
                        LiveCmd::Stop => break,
                    }
                }
                continue;
            }
            let st = if ever_connected {
                LiveState::Reconnecting
            } else {
                LiveState::Connecting
            };
            send_state(
                &ctx,
                &tx,
                st,
                if ever_connected {
                    "Reconnecting to MT5..."
                } else {
                    "Connecting to MT5..."
                },
            );
            match connect_login(&server, login, &password, &stop) {
                Ok((s, ep)) => {
                    session = Some((s, ep));
                    send_state(&ctx, &tx, LiveState::Live, "");
                    ever_connected = true;
                    backoff = 1;
                    next_refresh = Instant::now();
                    last_ping = Instant::now();
                    continue;
                }
                Err(LiveError::Stopped) => break,
                Err(e @ (LiveError::Auth(_) | LiveError::ServerNotFound(_))) => {
                    send_state(&ctx, &tx, LiveState::AuthFailed, &e.message());
                    // Park until the user retries (SyncNow) or 5 minutes pass.
                    let until = Instant::now() + Duration::from_secs(300);
                    loop {
                        if stop.load(Ordering::Relaxed) {
                            break 'outer;
                        }
                        let wait = until.saturating_duration_since(Instant::now());
                        if wait.is_zero() {
                            retry_at = Instant::now();
                            break;
                        }
                        match cmd_rx.recv_timeout(wait) {
                            Ok(LiveCmd::SyncNow) => {
                                retry_at = Instant::now();
                                break;
                            }
                            Ok(LiveCmd::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                                break 'outer;
                            }
                            Err(mpsc::RecvTimeoutError::Timeout) => {}
                        }
                    }
                    continue;
                }
                Err(e) => {
                    send_state(&ctx, &tx, LiveState::Reconnecting, &e.message());
                    retry_at = Instant::now() + Duration::from_secs(backoff);
                    backoff = (backoff * 2).min(30);
                    continue;
                }
            }
        }

        // Connected: refresh when due.
        if Instant::now() >= next_refresh {
            let res = refresh(&mut session.as_mut().unwrap().0, &stop);
            match res {
                Ok((account, deals)) => {
                    last_ping = Instant::now();
                    next_refresh = Instant::now() + Duration::from_secs(refresh_secs);
                    let endpoint = session.as_ref().unwrap().1.clone();
                    send(
                        &ctx,
                        &tx,
                        LiveMsg::Snapshot {
                            account,
                            deals,
                            endpoint,
                        },
                    );
                }
                Err(LiveError::Stopped) => break,
                Err(e) => {
                    session = None;
                    let auth = matches!(e, LiveError::Auth(_) | LiveError::ServerNotFound(_));
                    if auth {
                        send_state(&ctx, &tx, LiveState::AuthFailed, &e.message());
                        retry_at = Instant::now() + Duration::from_secs(300);
                    } else {
                        send_state(&ctx, &tx, LiveState::Reconnecting, &e.message());
                        retry_at = Instant::now() + Duration::from_secs(backoff);
                        backoff = (backoff * 2).min(30);
                    }
                    continue;
                }
            }
        }

        // Idle: sleep until the next refresh / keep-alive ping, or a UI command.
        let ping_due = last_ping + Duration::from_secs(25);
        let wake = next_refresh.min(ping_due);
        let wait = wake.saturating_duration_since(Instant::now());
        match cmd_rx.recv_timeout(wait) {
            Ok(LiveCmd::SyncNow) => next_refresh = Instant::now(),
            Ok(LiveCmd::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if stop.load(Ordering::Relaxed) {
            break;
        }
        if Instant::now() >= ping_due && Instant::now() < next_refresh {
            if let Err(e) = session.as_mut().unwrap().0.ping(&stop) {
                if matches!(e, LiveError::Stopped) {
                    break;
                }
                session = None;
                send_state(&ctx, &tx, LiveState::Reconnecting, &e.message());
                retry_at = Instant::now() + Duration::from_secs(backoff);
                backoff = (backoff * 2).min(30);
            } else {
                last_ping = Instant::now();
            }
        }
    }
    if let Some((mut s, _)) = session {
        s.logout(&stop);
    }
}

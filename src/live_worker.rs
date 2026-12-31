//! Background auto-sync worker for the active live MT5 account.
//!
//! One thread per active account: connects (with hard timeouts), logs in, loads the
//! account record + deal history, then keeps the session alive (ping every 25 s) and
//! refreshes every `refresh_secs`. The first history fetch is full; refreshes and
//! reconnects only ask for newer deals (with a short overlap; duplicates are ignored).
//! Snapshots are sent to the UI thread through a channel; the egui context is only
//! woken when a message arrives, so an idle app stays at ~0% CPU.

use crate::mt5_live::{self, Endpoint, LiveAccountInfo, LiveDeal, LiveError, LiveSession};
use eframe::egui;
use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

/// Deal time overlap (seconds) re-requested on every incremental history refresh.
/// Duplicate deals are ignored by the deal store, so the overlap only covers late edits
/// and clock skew at the edge.
const HISTORY_OVERLAP_SECS: u32 = 86_400;
/// Cap for waiting on the system keyring (Secret Service) on the worker thread.
const KEYRING_LOOKUP_TIMEOUT: Duration = Duration::from_secs(8);

/// Phases of a connect attempt, shown in the UI while connecting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveStage {
    FindingServer,
    OpeningConnection,
    SigningIn,
    LoadingAccount,
    LoadingHistory,
}

impl LiveStage {
    pub fn label(self) -> &'static str {
        match self {
            LiveStage::FindingServer => "Finding server…",
            LiveStage::OpeningConnection => "Opening connection…",
            LiveStage::SigningIn => "Signing in…",
            LiveStage::LoadingAccount => "Loading account…",
            LiveStage::LoadingHistory => "Loading history…",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveState {
    Offline,
    Connecting,
    Live,
    Reconnecting,
    AuthFailed,
    /// No password in the session cache or keyring — the UI opens the prefilled form.
    NeedsPassword,
}

impl LiveState {
    pub fn label(self) -> &'static str {
        match self {
            LiveState::Offline => "Offline",
            LiveState::Connecting => "Connecting",
            LiveState::Live => "Live",
            LiveState::Reconnecting => "Reconnecting",
            LiveState::AuthFailed => "Sign-in failed",
            LiveState::NeedsPassword => "Password needed",
        }
    }
}

#[derive(Clone, Debug)]
pub enum LiveMsg {
    State { state: LiveState, detail: String },
    /// Current phase of a connect attempt.
    Stage(LiveStage),
    /// A refresh is in flight (cleared by the next Snapshot or State change).
    Syncing,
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
    /// Start the worker thread. `password = None` means "load it from the system keyring
    /// on the worker thread" so a slow or locked Secret Service never blocks the UI.
    /// `history_from` is the newest deal time already stored for the account (Unix
    /// seconds); `None` asks for the full history once.
    pub fn spawn(
        server: String,
        login: String,
        password: Option<String>,
        history_from: Option<u32>,
        ctx: egui::Context,
        refresh_secs: u64,
    ) -> Result<Self, String> {
        // QA hook: simulate a spawn failure for screenshot/state verification.
        if crate::qa::var("TRADERLOG_QA_WORKER_FAIL").is_some_and(|v| v.trim() == "spawn") {
            return Err("simulated worker spawn failure".into());
        }
        let (msg_tx, rx) = mpsc::channel::<LiveMsg>();
        let (cmd_tx, cmd_rx) = mpsc::channel::<LiveCmd>();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = stop.clone();
        let stop_guard = stop.clone();
        let refresh = refresh_secs.max(15);
        let ctx_bg = ctx.clone();
        let tx_guard = msg_tx.clone();
        thread::Builder::new()
            .name("traderlog-mt5-live".into())
            .spawn(move || {
                // A panic or unexpected exit in the worker must never leave the UI stuck
                // on "Connecting…". `run` returns true for expected exits (stop request or
                // "password needed" after that state was already sent).
                let res = std::panic::catch_unwind(AssertUnwindSafe(|| {
                    run(
                        server, login, password, history_from, ctx_bg.clone(), refresh, msg_tx,
                        cmd_rx, stop_bg,
                    )
                }));
                let unexpected = match res {
                    Ok(expected) => !expected,
                    Err(_) => true,
                };
                if unexpected && !stop_guard.load(Ordering::Relaxed) {
                    send_state(
                        &ctx_bg,
                        &tx_guard,
                        LiveState::Offline,
                        "Sync stopped unexpectedly — try again",
                    );
                }
            })
            .map_err(|e| format!("Could not start the sync thread: {e}"))?;
        Ok(Self { rx, cmd_tx, stop })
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

/// History request window for the next fetch. `None` = full history; `Some(max_sec)`
/// asks from `max_sec - overlap` up to now so only newer deals come back.
fn history_range(history_from: Option<u32>) -> (u32, u32) {
    match history_from {
        Some(t) => (t.saturating_sub(HISTORY_OVERLAP_SECS), 0),
        None => (0, 0),
    }
}

/// Advance the high-water mark after a fetch.
fn advance_history(history_from: Option<u32>, deals: &[LiveDeal]) -> Option<u32> {
    let max = deals.iter().map(|d| d.time_sec).max();
    match (history_from, max) {
        (Some(h), Some(m)) => Some(h.max(m)),
        (Some(h), None) => Some(h),
        (None, Some(m)) => Some(m),
        (None, None) => None,
    }
}

/// Load the saved password on a helper thread, bounded by `KEYRING_LOOKUP_TIMEOUT`.
fn load_keyring_password(login: &str, server: &str) -> Result<Option<String>, String> {
    let (tx, rx) = mpsc::channel();
    let login_s = login.to_string();
    let server_s = server.to_string();
    thread::Builder::new()
        .name("traderlog-keyring-read".into())
        .spawn(move || {
            let _ = tx.send(mt5_live::keyring_lookup(&login_s, &server_s));
        })
        .map_err(|e| format!("Could not start keyring lookup: {e}"))?;
    match rx.recv_timeout(KEYRING_LOOKUP_TIMEOUT) {
        Ok(res) => res,
        Err(_) => Err("The system keyring did not respond — enter your password to go live".into()),
    }
}

fn fetch_history(
    session: &mut LiveSession,
    history_from: &mut Option<u32>,
    stop: &AtomicBool,
    deadline: Option<Instant>,
) -> Result<Vec<LiveDeal>, LiveError> {
    let (from, to) = history_range(*history_from);
    let deals = session.history_until(from, to, stop, deadline)?;
    *history_from = advance_history(*history_from, &deals);
    Ok(deals)
}

/// One bounded connect attempt: resolve host, open WSS, sign in, load account + history.
#[allow(clippy::too_many_arguments)]
fn attempt(
    server: &str,
    login: Option<i64>,
    password: &str,
    history_from: &mut Option<u32>,
    ctx: &egui::Context,
    tx: &Sender<LiveMsg>,
    stop: &AtomicBool,
    deadline: Instant,
) -> Result<(LiveSession, Endpoint, LiveAccountInfo, Vec<LiveDeal>), LiveError> {
    let login =
        login.ok_or_else(|| LiveError::Auth("Account number must be digits only".into()))?;
    let stage = |s: LiveStage| send(ctx, tx, LiveMsg::Stage(s));
    stage(LiveStage::FindingServer);
    let endpoint = mt5_live::resolve_server_until(server, deadline)?;
    stage(LiveStage::OpeningConnection);
    let mut session = LiveSession::open_until(&endpoint, stop, deadline)?;
    stage(LiveStage::SigningIn);
    session.login_until(login, password, &endpoint.host, stop, Some(deadline))?;
    stage(LiveStage::LoadingAccount);
    let account = session.account_info_until(stop, Some(deadline))?;
    stage(LiveStage::LoadingHistory);
    let deals = fetch_history(&mut session, history_from, stop, Some(deadline))?;
    Ok((session, endpoint, account, deals))
}

fn refresh(
    session: &mut LiveSession,
    history_from: &mut Option<u32>,
    stop: &AtomicBool,
) -> Result<(LiveAccountInfo, Vec<LiveDeal>), LiveError> {
    session.ping(stop)?;
    let account = session.account_info(stop)?;
    let deals = fetch_history(session, history_from, stop, None)?;
    Ok((account, deals))
}

#[allow(clippy::too_many_arguments)]
fn run(
    server: String,
    login_s: String,
    password: Option<String>,
    mut history_from: Option<u32>,
    ctx: egui::Context,
    refresh_secs: u64,
    tx: Sender<LiveMsg>,
    cmd_rx: Receiver<LiveCmd>,
    stop: Arc<AtomicBool>,
) -> bool {
    // QA hook: simulate a worker panic / early exit for screenshot verification.
    if let Some(kind) = crate::qa::var("TRADERLOG_QA_WORKER_FAIL") {
        match kind.trim() {
            "panic" => panic!("simulated live worker panic"),
            "exit" => return false,
            _ => {}
        }
    }
    // Keyring access happens here on the worker thread, never on the UI thread.
    let password = match password {
        Some(p) => p,
        None => match load_keyring_password(&login_s, &server) {
            Ok(Some(p)) => p,
            Ok(None) => {
                send_state(&ctx, &tx, LiveState::NeedsPassword, "");
                return true;
            }
            Err(e) => {
                send_state(&ctx, &tx, LiveState::NeedsPassword, &e);
                return true;
            }
        },
    };
    let login: Option<i64> = match login_s.trim().parse::<i64>() {
        Ok(n) if n > 0 => Some(n),
        _ => None,
    };
    let mut session: Option<(LiveSession, Endpoint)> = None;
    let mut backoff = 1u64;
    let mut retry_at = Instant::now();
    let mut auth_parked = false;
    let mut next_refresh = Instant::now();
    let mut last_ping = Instant::now();

    'outer: loop {
        if stop.load(Ordering::Relaxed) {
            break;
        }

        if auth_parked {
            // Auth failure parks until the user clicks Try again (SyncNow) or stops
            // sync — no silent 5-minute retries and no repeated toasts.
            match cmd_rx.recv() {
                Ok(LiveCmd::SyncNow) => {
                    auth_parked = false;
                    backoff = 1;
                    retry_at = Instant::now();
                }
                Ok(LiveCmd::Stop) | Err(_) => break,
            }
            continue;
        }

        if session.is_none() {
            let now = Instant::now();
            if now < retry_at {
                let wait = retry_at - now;
                match cmd_rx.recv_timeout(wait) {
                    Ok(LiveCmd::SyncNow) => retry_at = Instant::now(),
                    Ok(LiveCmd::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                }
                continue;
            }
            let deadline = Instant::now() + mt5_live::CONNECT_DEADLINE;
            let res = attempt(
                &server,
                login,
                &password,
                &mut history_from,
                &ctx,
                &tx,
                &stop,
                deadline,
            );
            match res {
                Ok((s, ep, account, deals)) => {
                    session = Some((s, ep.clone()));
                    backoff = 1;
                    next_refresh = Instant::now() + Duration::from_secs(refresh_secs);
                    last_ping = Instant::now();
                    send_state(&ctx, &tx, LiveState::Live, "");
                    send(
                        &ctx,
                        &tx,
                        LiveMsg::Snapshot {
                            account,
                            deals,
                            endpoint: ep,
                        },
                    );
                    continue;
                }
                Err(LiveError::Stopped) => break,
                Err(e @ (LiveError::Auth(_) | LiveError::ServerNotFound(_))) => {
                    send_state(&ctx, &tx, LiveState::AuthFailed, &e.message());
                    auth_parked = true;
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
            let endpoint = session.as_ref().unwrap().1.clone();
            send(&ctx, &tx, LiveMsg::Syncing);
            let res = refresh(&mut session.as_mut().unwrap().0, &mut history_from, &stop);
            match res {
                Ok((account, deals)) => {
                    last_ping = Instant::now();
                    next_refresh = Instant::now() + Duration::from_secs(refresh_secs);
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
                    if matches!(e, LiveError::Auth(_) | LiveError::ServerNotFound(_)) {
                        send_state(&ctx, &tx, LiveState::AuthFailed, &e.message());
                        auth_parked = true;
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
            break 'outer;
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
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deal(time_sec: u32) -> LiveDeal {
        LiveDeal {
            time_sec,
            ..Default::default()
        }
    }

    #[test]
    fn history_range_full_once_then_incremental_with_overlap() {
        assert_eq!(history_range(None), (0, 0));
        assert_eq!(history_range(Some(100_000)), (13_600, 0));
        // Very early timestamps clamp at zero instead of wrapping.
        assert_eq!(history_range(Some(100)), (0, 0));
    }

    #[test]
    fn advance_history_keeps_the_newest_deal_time() {
        assert_eq!(advance_history(None, &[]), None);
        assert_eq!(advance_history(None, &[deal(10), deal(40), deal(25)]), Some(40));
        assert_eq!(advance_history(Some(40), &[]), Some(40));
        assert_eq!(advance_history(Some(40), &[deal(30)]), Some(40));
        assert_eq!(advance_history(Some(40), &[deal(41), deal(50)]), Some(50));
    }
}

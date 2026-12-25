//! Downloads the two feeds on a quiet background thread, one request each, only when asked.
use super::{describe, local_time, settings, NEW_NUMBERS};
use horizon::data::{sample_life, sample_market, Life, Market};
use horizon::feed::{self, FeedError};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW;

struct Source<T> {
    connected: bool,
    /// The last good numbers and when they came.
    data: Option<(T, String)>,
    problem: Option<FeedError>,
}

impl<T> Default for Source<T> {
    fn default() -> Self {
        Self { connected: false, data: None, problem: None }
    }
}

#[derive(Default)]
struct State {
    ready: bool,
    /// Goes up when the connections change, so an answer to an old question is dropped.
    round: u32,
    market: Source<Market>,
    life: Source<Life>,
    /// Tries in a row that couldn't reach an app at all.
    unreached: u32,
}

pub struct Shown {
    pub market: Option<Market>,
    pub life: Option<Life>,
    pub note: String,
    pub tip: String,
    /// Your own numbers, not the sample.
    pub real: bool,
}

pub struct Updates {
    state: Arc<Mutex<State>>,
    wake: Sender<()>,
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn read<T: serde::de::DeserializeOwned>(target: &str) -> Option<Result<T, FeedError>> {
    let saved = settings::load(target)?;
    Some(feed::fetch(&saved.address, &saved.key))
}

fn keep<T>(source: &mut Source<T>, answer: Option<Result<T, FeedError>>, time: &str) {
    source.connected = answer.is_some();
    match answer {
        Some(Ok(data)) => {
            source.data = Some((data, time.to_string()));
            source.problem = None;
        }
        Some(Err(problem)) => source.problem = Some(problem),
        None => *source = Source::default(),
    }
}

fn status<T>(name: &str, source: &Source<T>) -> Option<String> {
    let problem = source.problem.as_ref()?;
    Some(match &source.data {
        Some((_, time)) => format!("{name}: {problem}, showing {time}"),
        None => format!("{name}: {problem}"),
    })
}

impl Updates {
    pub fn start(window: windows_sys::Win32::Foundation::HWND) -> Self {
        let state = Arc::new(Mutex::new(State::default()));
        let (wake, asked) = channel::<()>();
        let (shared, window) = (state.clone(), window as usize);
        std::thread::spawn(move || {
            while asked.recv().is_ok() {
                while asked.try_recv().is_ok() {} // several requests need one answer
                let round = lock(&shared).round;
                let (market, life) = (read(settings::STOCKPULSE), read(settings::FLOW_STATE));
                let now = describe(&local_time());
                let time = format!("{:02}:{:02}", now.hour, now.minute);
                {
                    let mut state = lock(&shared);
                    if state.round != round {
                        continue;
                    }
                    keep(&mut state.market, market, &time);
                    keep(&mut state.life, life, &time);
                    state.ready = true;
                    let offline = [&state.market.problem, &state.life.problem].contains(&&Some(FeedError::Offline));
                    state.unreached = if offline { state.unreached.saturating_add(1) } else { 0 };
                }
                unsafe { PostMessageW(window as _, NEW_NUMBERS, 0, 0) };
            }
        });
        Self { state, wake }
    }

    pub fn ask(&self) {
        let _ = self.wake.send(());
    }

    /// Tries in a row that couldn't reach an app at all, so the next one can come sooner.
    pub fn unreached(&self) -> u32 {
        lock(&self.state).unreached
    }

    /// After the connections changed.
    pub fn forget(&self) {
        let mut state = lock(&self.state);
        *state = State { round: state.round + 1, ..State::default() };
    }

    pub fn shown(&self) -> Shown {
        let state = lock(&self.state);
        if !state.ready {
            return Shown { market: None, life: None, note: "Getting your numbers".into(), tip: "Horizon".into(), real: false };
        }
        if !state.market.connected && !state.life.connected {
            let mut market = sample_market();
            market.live = false;
            return Shown {
                market: Some(market),
                life: Some(sample_life()),
                note: "Sample data, not connected yet".into(),
                tip: "Horizon: sample data. Click to connect your apps".into(),
                real: false,
            };
        }
        let problems: Vec<String> = [status("StockPulse", &state.market), status("Flow State", &state.life)].into_iter().flatten().collect();
        let newest = state.market.data.as_ref().map(|d| &d.1).into_iter().chain(state.life.data.as_ref().map(|d| &d.1)).max();
        let note = match (problems.first(), newest) {
            (Some(problem), _) => problem.clone(),
            (None, Some(time)) => format!("Updated {time}"),
            (None, None) => String::new(),
        };
        let tip = if problems.is_empty() { format!("Horizon: {}", note.to_lowercase()) } else { problems.join("\n") };
        Shown { market: state.market.data.as_ref().map(|d| d.0.clone()), life: state.life.data.as_ref().map(|d| d.0.clone()), note, tip, real: true }
    }
}

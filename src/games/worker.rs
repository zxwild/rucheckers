//! Cancellable background search shared by game modes.
//!
//! On desktop targets each search runs in an OS thread. In the browser (`wasm32`) it runs
//! inside a dedicated Web Worker so the interface stays responsive while the computer thinks.

use super::russian::board::Square as RussianSquare;
use super::russian::moves::Move as RussianMove;
use super::russian::rules::DrawCounters;
use super::ugolki::HomeSide;
use super::{choose_move, Color, GameKind, GameState, Move, Position, Square, Style};
use std::sync::atomic::AtomicBool;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::atomic::Ordering;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::mpsc::{channel, Receiver, TryRecvError};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::Arc;
#[cfg(not(target_arch = "wasm32"))]
use std::thread;

#[derive(Debug)]
pub enum JobStatus {
    Running,
    Done(Option<Move>),
    Failed,
}

// ---------------------------------------------------------------------------
// Native OS-thread implementation
// ---------------------------------------------------------------------------

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug)]
pub struct SearchJob {
    receiver: Receiver<Option<Move>>,
    stop: Arc<AtomicBool>,
}

#[cfg(not(target_arch = "wasm32"))]
impl SearchJob {
    #[must_use]
    pub fn start(state: GameState, history: Vec<Position>, level: u8, style: Style, seed: u64) -> Self {
        let (sender, receiver) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let _ = thread::Builder::new()
            .name("board-game-ai".into())
            .spawn(move || {
                let answer = choose_move(state, &history, level, style, seed, &flag);
                let _ = sender.send(answer);
            });
        Self { receiver, stop }
    }

    #[must_use]
    pub fn poll(&self) -> JobStatus {
        match self.receiver.try_recv() {
            Ok(answer) => JobStatus::Done(answer),
            Err(TryRecvError::Empty) => JobStatus::Running,
            Err(TryRecvError::Disconnected) => JobStatus::Failed,
        }
    }

    pub fn cancel(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Drop for SearchJob {
    fn drop(&mut self) {
        self.cancel();
    }
}

// ---------------------------------------------------------------------------
// Browser Web Worker implementation (`wasm32`)
// ---------------------------------------------------------------------------

/// Tag byte sent by the Web Worker once its WASM module has initialized.
pub const WORKER_MSG_READY: u8 = 0;
/// Tag byte prefixing a completed search response from the Web Worker.
pub const WORKER_MSG_RESULT: u8 = 1;
/// Tag byte sent by the Web Worker bootstrapper if WASM initialization fails.
pub const WORKER_MSG_ERROR: u8 = 2;

#[cfg(target_arch = "wasm32")]
mod web {
    use super::{
        decode_search_response, encode_search_request, GameState, JobStatus, Move, Position, Style,
        WORKER_MSG_ERROR, WORKER_MSG_READY, WORKER_MSG_RESULT,
    };
    use std::cell::{Cell, RefCell};
    use std::fmt;
    use std::rc::Rc;
    use wasm_bindgen::closure::Closure;
    use wasm_bindgen::JsCast;
    use web_sys::{ErrorEvent, MessageEvent, Worker};

    /// Relative URL of the classic Web Worker loader script emitted next to `index.html`.
    const WORKER_SCRIPT_URL: &str = "./ai_worker_loader.js";

    enum SlotOutcome {
        Running,
        Done(Option<Move>),
        Failed,
    }

    struct WorkerShared {
        ready: bool,
        active_job: Option<u32>,
        pending_frame: Option<Vec<u8>>,
        outcome: SlotOutcome,
    }

    struct WorkerHandle {
        worker: Worker,
        shared: Rc<RefCell<WorkerShared>>,
        _on_message: Closure<dyn FnMut(MessageEvent)>,
        _on_error: Closure<dyn FnMut(ErrorEvent)>,
    }

    impl WorkerHandle {
        fn spawn() -> Option<Self> {
            let worker = Worker::new(WORKER_SCRIPT_URL).ok()?;
            let shared = Rc::new(RefCell::new(WorkerShared {
                ready: false,
                active_job: None,
                pending_frame: None,
                outcome: SlotOutcome::Running,
            }));

            let worker_for_msg = worker.clone();
            let shared_for_msg = Rc::clone(&shared);
            let on_message = Closure::wrap(Box::new(move |event: MessageEvent| {
                let Ok(array) = event.data().dyn_into::<js_sys::Uint8Array>() else {
                    return;
                };
                let bytes = array.to_vec();
                let Some((&tag, rest)) = bytes.split_first() else {
                    return;
                };
                match tag {
                    WORKER_MSG_READY => {
                        let frame = {
                            let mut state = shared_for_msg.borrow_mut();
                            state.ready = true;
                            state.pending_frame.take()
                        };
                        if let Some(frame) = frame {
                            let payload = js_sys::Uint8Array::from(frame.as_slice());
                            if worker_for_msg.post_message(&payload).is_err() {
                                shared_for_msg.borrow_mut().outcome = SlotOutcome::Failed;
                            }
                        }
                    }
                    WORKER_MSG_RESULT => {
                        if rest.len() < 4 {
                            shared_for_msg.borrow_mut().outcome = SlotOutcome::Failed;
                            return;
                        }
                        let job_id = u32::from_le_bytes([rest[0], rest[1], rest[2], rest[3]]);
                        let mut state = shared_for_msg.borrow_mut();
                        if state.active_job != Some(job_id) {
                            return;
                        }
                        state.active_job = None;
                        state.outcome = match decode_search_response(&rest[4..]) {
                            Some(mv) => SlotOutcome::Done(mv),
                            None => SlotOutcome::Failed,
                        };
                    }
                    WORKER_MSG_ERROR => {
                        let mut state = shared_for_msg.borrow_mut();
                        state.active_job = None;
                        state.pending_frame = None;
                        state.outcome = SlotOutcome::Failed;
                    }
                    _ => {}
                }
            }) as Box<dyn FnMut(MessageEvent)>);

            let shared_for_err = Rc::clone(&shared);
            let on_error = Closure::wrap(Box::new(move |_event: ErrorEvent| {
                let mut state = shared_for_err.borrow_mut();
                state.active_job = None;
                state.pending_frame = None;
                state.outcome = SlotOutcome::Failed;
            }) as Box<dyn FnMut(ErrorEvent)>);

            worker.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
            worker.set_onerror(Some(on_error.as_ref().unchecked_ref()));

            Some(Self {
                worker,
                shared,
                _on_message: on_message,
                _on_error: on_error,
            })
        }

        fn start_job(&self, job_id: u32, request: &[u8]) -> bool {
            let mut frame = Vec::with_capacity(4 + request.len());
            frame.extend_from_slice(&job_id.to_le_bytes());
            frame.extend_from_slice(request);

            let ready = {
                let mut state = self.shared.borrow_mut();
                state.active_job = Some(job_id);
                state.outcome = SlotOutcome::Running;
                if state.ready {
                    state.pending_frame = None;
                    true
                } else {
                    state.pending_frame = Some(frame.clone());
                    false
                }
            };
            if ready {
                let payload = js_sys::Uint8Array::from(frame.as_slice());
                if self.worker.post_message(&payload).is_err() {
                    let mut state = self.shared.borrow_mut();
                    state.active_job = None;
                    state.outcome = SlotOutcome::Failed;
                    return false;
                }
            }
            true
        }

        fn terminate(self) {
            self.worker.set_onmessage(None);
            self.worker.set_onerror(None);
            self.worker.terminate();
        }
    }

    thread_local! {
        static NEXT_JOB_ID: Cell<u32> = const { Cell::new(1) };
        static IDLE_WORKER: RefCell<Option<WorkerHandle>> = const { RefCell::new(None) };
    }

    fn next_job_id() -> u32 {
        NEXT_JOB_ID.with(|cell| {
            let id = cell.get();
            cell.set(id.wrapping_add(1).max(1));
            id
        })
    }

    pub struct SearchJob {
        handle: RefCell<Option<WorkerHandle>>,
        finished: Cell<bool>,
    }

    impl fmt::Debug for SearchJob {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.debug_struct("SearchJob")
                .field("finished", &self.finished.get())
                .finish_non_exhaustive()
        }
    }

    impl SearchJob {
        #[must_use]
        #[allow(clippy::needless_pass_by_value)]
        pub fn start(state: GameState, history: Vec<Position>, level: u8, style: Style, seed: u64) -> Self {
            let job_id = next_job_id();
            let request = encode_search_request(state, &history, level, style, seed);
            let handle = IDLE_WORKER
                .with(|slot| slot.borrow_mut().take())
                .or_else(WorkerHandle::spawn);

            if let Some(worker) = handle {
                if worker.start_job(job_id, &request) {
                    return Self {
                        handle: RefCell::new(Some(worker)),
                        finished: Cell::new(false),
                    };
                }
                worker.terminate();
            }

            Self {
                handle: RefCell::new(None),
                finished: Cell::new(true),
            }
        }

        #[must_use]
        pub fn poll(&self) -> JobStatus {
            let Some(handle_ref) = self.handle.borrow().as_ref().map(|h| Rc::clone(&h.shared)) else {
                return JobStatus::Failed;
            };
            let result = {
                let mut shared = handle_ref.borrow_mut();
                match std::mem::replace(&mut shared.outcome, SlotOutcome::Running) {
                    SlotOutcome::Running => return JobStatus::Running,
                    SlotOutcome::Done(mv) => JobStatus::Done(mv),
                    SlotOutcome::Failed => JobStatus::Failed,
                }
            };
            self.finished.set(true);
            if let Some(worker) = self.handle.borrow_mut().take() {
                if matches!(result, JobStatus::Done(_)) {
                    // Reuse the already-instantiated worker for the next move.
                    IDLE_WORKER.with(|slot| {
                        if let Some(previous) = slot.borrow_mut().replace(worker) {
                            previous.terminate();
                        }
                    });
                } else {
                    worker.terminate();
                }
            }
            result
        }

        pub fn cancel(&self) {
            self.finished.set(true);
            if let Some(worker) = self.handle.borrow_mut().take() {
                // Without SharedArrayBuffer, terminating the worker stops the search immediately.
                worker.terminate();
            }
        }
    }

    impl Drop for SearchJob {
        fn drop(&mut self) {
            if !self.finished.get() {
                self.cancel();
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
pub use web::SearchJob;

// ---------------------------------------------------------------------------
// Wire encoding for running `choose_move` across a Web Worker boundary
// ---------------------------------------------------------------------------

const WIRE_VERSION: u8 = 1;

/// Decoded request for [`choose_move`].
pub struct SearchRequest {
    pub state: GameState,
    pub history: Vec<Position>,
    pub level: u8,
    pub style: Style,
    pub seed: u64,
}

/// Encodes a search request into a compact binary payload for a Web Worker.
#[must_use]
pub fn encode_search_request(
    state: GameState,
    history: &[Position],
    level: u8,
    style: Style,
    seed: u64,
) -> Vec<u8> {
    let mut out = Vec::with_capacity(64 + history.len() * 27);
    out.push(WIRE_VERSION);
    encode_position(state.pos, &mut out);
    match state.pos.game {
        GameKind::RussianDraughts => {
            let counters = state.russian_counters().unwrap_or_default();
            out.push(counters.kings_vs_king);
            out.push(counters.kings_only);
            out.push(counters.balance);
            out.push(counters.main_road);
        }
        GameKind::Ugolki => {
            let ply = state.ugolki_ply().unwrap_or(0);
            out.extend_from_slice(&ply.to_le_bytes());
        }
    }
    out.push(level);
    out.push(u8::from(style.block_home_exit));
    out.extend_from_slice(&seed.to_le_bytes());
    out.extend_from_slice(&(history.len() as u32).to_le_bytes());
    for &pos in history {
        encode_position(pos, &mut out);
    }
    out
}

/// Decodes a binary payload produced by [`encode_search_request`].
#[must_use]
pub fn decode_search_request(bytes: &[u8]) -> Option<SearchRequest> {
    let mut reader = Reader::new(bytes);
    if reader.u8()? != WIRE_VERSION {
        return None;
    }
    let pos = decode_position(&mut reader)?;
    let state = match pos.game {
        GameKind::RussianDraughts => {
            let counters = DrawCounters {
                kings_vs_king: reader.u8()?,
                kings_only: reader.u8()?,
                balance: reader.u8()?,
                main_road: reader.u8()?,
            };
            GameState::from_russian_parts(pos, counters)
        }
        GameKind::Ugolki => {
            let ply = reader.u16()?;
            GameState::from_ugolki_parts(pos, ply)
        }
    };
    let level = reader.u8()?;
    let style = Style {
        block_home_exit: reader.u8()? != 0,
    };
    let seed = reader.u64()?;
    let history_len = reader.u32()? as usize;
    let mut history = Vec::with_capacity(history_len.min(4096));
    for _ in 0..history_len {
        history.push(decode_position(&mut reader)?);
    }
    if !reader.is_empty() {
        return None;
    }
    Some(SearchRequest {
        state,
        history,
        level,
        style,
        seed,
    })
}

/// Encodes a search result (`Option<Move>`) into a compact binary payload.
#[must_use]
pub fn encode_search_response(answer: Option<Move>) -> Vec<u8> {
    let mut out = Vec::with_capacity(32);
    let Some(mv) = answer else {
        out.push(0);
        return out;
    };
    out.push(1);
    if let Some(russian) = mv.russian {
        out.push(1);
        out.push(russian.from().index() as u8);
        let path = russian.path();
        out.push(path.len() as u8);
        for &sq in path {
            out.push(sq.index() as u8);
        }
        out.extend_from_slice(&russian.captured().to_le_bytes());
        out.push(russian.promo_raw());
    } else {
        out.push(0);
        out.push(mv.from().index() as u8);
        let path = mv.path();
        out.push(path.len() as u8);
        for &sq in path {
            out.push(sq.index() as u8);
        }
    }
    out
}

/// Decodes a binary payload produced by [`encode_search_response`].
#[must_use]
pub fn decode_search_response(bytes: &[u8]) -> Option<Option<Move>> {
    let mut reader = Reader::new(bytes);
    match reader.u8()? {
        0 => reader.is_empty().then_some(None),
        1 => {
            let is_russian = reader.u8()?;
            let mv = match is_russian {
                1 => {
                    let from = RussianSquare::from_index(usize::from(reader.u8()?))?;
                    let len = usize::from(reader.u8()?);
                    let mut path = Vec::with_capacity(len);
                    for _ in 0..len {
                        path.push(RussianSquare::from_index(usize::from(reader.u8()?))?);
                    }
                    let captured = reader.u32()?;
                    let promo = reader.u8()?;
                    Move::from_russian(RussianMove::from_wire_parts(from, &path, captured, promo)?)
                }
                0 => {
                    let from = Square::from_index(usize::from(reader.u8()?))?;
                    let len = usize::from(reader.u8()?);
                    if len == 0 || len > 64 {
                        return None;
                    }
                    let mut path = Vec::with_capacity(len);
                    for _ in 0..len {
                        path.push(Square::from_index(usize::from(reader.u8()?))?);
                    }
                    Move::route(from, &path)
                }
                _ => return None,
            };
            reader.is_empty().then_some(Some(mv))
        }
        _ => None,
    }
}

/// Runs a binary search request and returns the encoded response.
///
/// Called by the browser Web Worker (`src/bin/ai_worker.rs`).
#[must_use]
pub fn handle_worker_request(bytes: &[u8]) -> Option<Vec<u8>> {
    let req = decode_search_request(bytes)?;
    let stop = AtomicBool::new(false);
    let answer = choose_move(req.state, &req.history, req.level, req.style, req.seed, &stop);
    Some(encode_search_response(answer))
}

fn encode_position(pos: Position, out: &mut Vec<u8>) {
    out.extend_from_slice(&pos.white.to_le_bytes());
    out.extend_from_slice(&pos.black.to_le_bytes());
    out.extend_from_slice(&pos.kings.to_le_bytes());
    out.push(match pos.side {
        Color::White => 0,
        Color::Black => 1,
    });
    out.push(match pos.game {
        GameKind::RussianDraughts => 0,
        GameKind::Ugolki => 1,
    });
    out.push(match pos.home_side {
        HomeSide::Left => 0,
        HomeSide::Right => 1,
    });
}

fn decode_position(reader: &mut Reader<'_>) -> Option<Position> {
    let white = reader.u64()?;
    let black = reader.u64()?;
    let kings = reader.u64()?;
    let side = match reader.u8()? {
        0 => Color::White,
        1 => Color::Black,
        _ => return None,
    };
    let game = match reader.u8()? {
        0 => GameKind::RussianDraughts,
        1 => GameKind::Ugolki,
        _ => return None,
    };
    let home_side = match reader.u8()? {
        0 => HomeSide::Left,
        1 => HomeSide::Right,
        _ => return None,
    };
    Some(Position {
        white,
        black,
        kings,
        side,
        game,
        home_side,
    })
}

struct Reader<'a> {
    bytes: &'a [u8],
}

impl<'a> Reader<'a> {
    const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes }
    }

    const fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (head, tail) = self.bytes.split_at_checked(n)?;
        self.bytes = tail;
        Some(head)
    }

    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }

    fn u16(&mut self) -> Option<u16> {
        let b = self.take(2)?;
        Some(u16::from_le_bytes([b[0], b[1]]))
    }

    fn u32(&mut self) -> Option<u32> {
        let b = self.take(4)?;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn u64(&mut self) -> Option<u64> {
        let b = self.take(8)?;
        Some(u64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_round_trip_russian_draughts() {
        let mut state = GameState::new(Position::initial());
        let first = state.legal_moves()[0];
        let history = vec![state.pos];
        state = state.after(&first);

        let encoded = encode_search_request(state, &history, 3, Style::default(), 12345);
        let decoded = decode_search_request(&encoded).expect("valid request");
        assert_eq!(decoded.state, state);
        assert_eq!(decoded.history, history);
        assert_eq!(decoded.level, 3);
        assert_eq!(decoded.style, Style::default());
        assert_eq!(decoded.seed, 12345);

        let response = handle_worker_request(&encoded).expect("worker search");
        let answer = decode_search_response(&response).expect("valid response");
        let mv = answer.expect("legal move");
        assert!(state.legal_moves().contains(&mv));
    }

    #[test]
    fn wire_round_trip_ugolki() {
        let pos = Position::initial_with_home(GameKind::Ugolki, HomeSide::Right);
        let mut state = GameState::new(pos);
        let first = state.legal_moves()[0];
        let history = vec![state.pos];
        state = state.after(&first);
        let style = Style {
            block_home_exit: false,
        };

        let encoded = encode_search_request(state, &history, 2, style, 98765);
        let decoded = decode_search_request(&encoded).expect("valid request");
        assert_eq!(decoded.state, state);
        assert_eq!(decoded.history, history);
        assert_eq!(decoded.level, 2);
        assert_eq!(decoded.style, style);
        assert_eq!(decoded.seed, 98765);

        let response = handle_worker_request(&encoded).expect("worker search");
        let answer = decode_search_response(&response).expect("valid response");
        let mv = answer.expect("legal move");
        assert!(state.legal_moves().contains(&mv));
    }

    #[test]
    fn wire_round_trip_none_response() {
        let bytes = encode_search_response(None);
        assert_eq!(decode_search_response(&bytes), Some(None));
    }
}

//! UI Automation on worker threads, never on a window thread (Milestone 2 plan, section 5). Each request carries a
//! deadline; a worker that misses it is marked lost and replaced, because a thread blocked inside COM cannot be stopped
//! safely. A lost worker ends by itself once the app answers or UI Automation's own timeout fires. At most
//! `MAX_LOST` lost workers may exist at once, so a badly hung app cannot make EsyPilot pile up threads.
use super::error::ToolError;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
use windows::Win32::UI::Accessibility::{CUIAutomation8, IUIAutomation2};

pub const CONNECTION_TIMEOUT_MS: u32 = 2000;
pub const TRANSACTION_TIMEOUT_MS: u32 = 5000;
pub const MAX_LOST: usize = 4;
/// Extra time over a request's deadline before the worker is given up.
const MARGIN: Duration = Duration::from_millis(500);

type Job = Box<dyn FnOnce(&IUIAutomation2) + Send>;

struct Worker {
    id: u64,
    tx: Sender<Job>,
    lost: Arc<AtomicBool>,
}

#[derive(Default)]
struct Pool {
    current: Option<Worker>,
    next_id: u64,
    replaced: usize,
}

static POOL: Mutex<Option<Pool>> = Mutex::new(None);
static LOST_NOW: AtomicUsize = AtomicUsize::new(0);

fn spawn(id: u64) -> Result<Worker, ToolError> {
    let (tx, rx) = channel::<Job>();
    let (ready_tx, ready_rx) = channel();
    let lost = Arc::new(AtomicBool::new(false));
    let lost_flag = lost.clone();
    std::thread::Builder::new().name(format!("uia-{id}")).spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        match unsafe { CoCreateInstance::<_, IUIAutomation2>(&CUIAutomation8, None, CLSCTX_INPROC_SERVER) } {
            Ok(uia) => {
                unsafe {
                    let _ = uia.SetConnectionTimeout(CONNECTION_TIMEOUT_MS);
                    let _ = uia.SetTransactionTimeout(TRANSACTION_TIMEOUT_MS);
                }
                let _ = ready_tx.send(Ok(()));
                for job in rx {
                    job(&uia);
                }
            }
            Err(e) => {
                let _ = ready_tx.send(Err(ToolError::Failed(format!("UI Automation is not available: {e}"))));
            }
        }
        unsafe { CoUninitialize() };
        if lost_flag.load(Ordering::SeqCst) {
            LOST_NOW.fetch_sub(1, Ordering::SeqCst);
            info!("uia worker {id}, given up earlier, has finished");
        }
    }).map_err(|e| ToolError::Failed(format!("no worker thread: {e}")))?;
    ready_rx.recv_timeout(Duration::from_secs(10)).map_err(|_| ToolError::Failed("UI Automation did not start".into()))??;
    Ok(Worker { id, tx, lost })
}

/// Runs `f` on a UI Automation worker. If no answer comes within `deadline` (plus a small margin) the result is
/// `AppNotResponding` and later calls go to a fresh worker.
pub fn call<T: Send + 'static>(deadline: Duration, f: impl FnOnce(&IUIAutomation2) -> Result<T, ToolError> + Send + 'static) -> Result<T, ToolError> {
    let (id, tx) = {
        let mut guard = POOL.lock().unwrap();
        let pool = guard.get_or_insert_with(Pool::default);
        if pool.current.is_none() {
            if LOST_NOW.load(Ordering::SeqCst) >= MAX_LOST {
                return Err(ToolError::AppNotResponding(format!("{MAX_LOST} earlier requests are still waiting for apps that stopped answering; try again shortly")));
            }
            pool.next_id += 1;
            pool.current = Some(spawn(pool.next_id)?);
        }
        let w = pool.current.as_ref().unwrap();
        (w.id, w.tx.clone())
    };
    let (rtx, rrx) = channel();
    tx.send(Box::new(move |uia| {
        let _ = rtx.send(f(uia));
    })).map_err(|_| ToolError::Failed("the worker stopped".into()))?;
    drop(tx);
    match rrx.recv_timeout(deadline + MARGIN) {
        Ok(r) => r,
        Err(_) => {
            let mut guard = POOL.lock().unwrap();
            let pool = guard.get_or_insert_with(Pool::default);
            if pool.current.as_ref().is_some_and(|w| w.id == id) {
                let w = pool.current.take().unwrap();
                w.lost.store(true, Ordering::SeqCst);
                LOST_NOW.fetch_add(1, Ordering::SeqCst);
                pool.replaced += 1;
                warn!("uia worker {id} gave no answer within {} ms; a new one takes over", (deadline + MARGIN).as_millis());
            }
            Err(ToolError::AppNotResponding(format!("no answer within {} ms", (deadline + MARGIN).as_millis())))
        }
    }
}

/// (workers replaced so far, lost workers still running)
pub fn stats() -> (usize, usize) {
    let replaced = POOL.lock().unwrap().as_ref().map_or(0, |p| p.replaced);
    (replaced, LOST_NOW.load(Ordering::SeqCst))
}

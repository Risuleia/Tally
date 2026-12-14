use std::collections::HashMap;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::ptr;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use windows::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, ERROR_SUCCESS};
use windows::Win32::System::Diagnostics::Etw::{
    CONTROLTRACE_HANDLE, CloseTrace, ControlTraceW, EVENT_RECORD, EVENT_TRACE_CONTROL_STOP,
    EVENT_TRACE_FLAG_DISK_IO, EVENT_TRACE_FLAG_NETWORK_TCPIP, EVENT_TRACE_LOGFILEW,
    EVENT_TRACE_PROPERTIES, EVENT_TRACE_REAL_TIME_MODE, EVENT_TRACE_SYSTEM_LOGGER_MODE, OpenTraceW,
    PROCESS_TRACE_MODE_EVENT_RECORD, PROCESS_TRACE_MODE_REAL_TIME, ProcessTrace, StartTraceW,
    SystemTraceControlGuid, WNODE_FLAG_TRACED_GUID,
};
use windows::Win32::System::Threading::{
    GetProcessIdOfThread, OpenThread, THREAD_QUERY_LIMITED_INFORMATION,
};
use windows::core::{PCWSTR, PWSTR};

const SESSION_NAME: &str = "TallyKernelSampler";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum NetProto {
    Tcp,
    Udp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct PortKey {
    pub pid: u32,
    pub proto: NetProto,
    pub local_port: u16,
}

#[derive(Default)]
struct EtwTotals {
    disk_by_pid: HashMap<u32, u64>,
    net_by_pid: HashMap<u32, u64>,
    net_by_port: HashMap<PortKey, u64>,
    tid_to_pid: HashMap<u32, u32>,
}

#[derive(Default)]
pub(super) struct EtwSnapshot {
    pub disk_bytes: HashMap<u32, u64>,
    pub net_bytes: HashMap<u32, u64>,
    pub port_bytes: HashMap<PortKey, u64>,
}

struct TraceContext {
    totals: Arc<Mutex<EtwTotals>>,
}

pub(super) struct EtwSession {
    totals: Arc<Mutex<EtwTotals>>,
    session_handle: CONTROLTRACE_HANDLE,
    worker: Option<JoinHandle<()>>,
    active: bool,
    access_denied: bool,
}

impl EtwSession {
    pub(super) fn new() -> Self {
        Self {
            totals: Arc::new(Mutex::new(EtwTotals::default())),
            session_handle: CONTROLTRACE_HANDLE::default(),
            worker: None,
            active: false,
            access_denied: false,
        }
    }

    pub(super) fn is_active(&self) -> bool {
        self.active
    }

    pub(super) fn ensure_running(&mut self, want: bool) {
        if !want {
            if self.active {
                self.stop();
            }
            return;
        }
        if self.active || self.access_denied {
            return;
        }
        self.start();
    }

    pub(super) fn snapshot(&self, out: &mut EtwSnapshot) {
        if !self.active {
            return;
        }
        if let Ok(guard) = self.totals.lock() {
            out.disk_bytes.clone_from(&guard.disk_by_pid);
            out.net_bytes.clone_from(&guard.net_by_pid);
            out.port_bytes.clone_from(&guard.net_by_port);
        }
    }

    fn start(&mut self) {
        let name_w = to_wide_null(SESSION_NAME);
        let mut props_buf = build_properties_buf(&name_w);
        let props_ptr = props_buf.as_mut_ptr().cast::<EVENT_TRACE_PROPERTIES>();

        let _ = unsafe {
            ControlTraceW(
                CONTROLTRACE_HANDLE::default(),
                PCWSTR(name_w.as_ptr()),
                props_ptr,
                EVENT_TRACE_CONTROL_STOP,
            )
        };
        props_buf = build_properties_buf(&name_w);
        let props_ptr = props_buf.as_mut_ptr().cast::<EVENT_TRACE_PROPERTIES>();

        let mut handle = CONTROLTRACE_HANDLE::default();
        let err = unsafe { StartTraceW(&mut handle, PCWSTR(name_w.as_ptr()), props_ptr) };
        if err == ERROR_ACCESS_DENIED {
            self.access_denied = true;
            return;
        }
        if err != ERROR_SUCCESS {
            return;
        }

        let totals = Arc::clone(&self.totals);
        let worker = thread::Builder::new()
            .name("tally-etw".to_owned())
            .spawn(move || run_consumer(totals))
            .ok();

        if worker.is_none() {
            stop_session(handle, &name_w);
            return;
        }

        self.session_handle = handle;
        self.worker = worker;
        self.active = true;
    }

    fn stop(&mut self) {
        let name_w = to_wide_null(SESSION_NAME);
        stop_session(self.session_handle, &name_w);
        if let Some(join) = self.worker.take() {
            let _ = join.join();
        }
        self.session_handle = CONTROLTRACE_HANDLE::default();
        self.active = false;
    }
}

impl Drop for EtwSession {
    fn drop(&mut self) {
        if self.active {
            self.stop();
        }
    }
}

fn build_properties_buf(name_w: &[u16]) -> Vec<u8> {
    let props_sz = size_of::<EVENT_TRACE_PROPERTIES>();
    let name_bytes = name_w.len() * size_of::<u16>();
    let mut buf = vec![0u8; props_sz + name_bytes];

    let props = unsafe { &mut *buf.as_mut_ptr().cast::<EVENT_TRACE_PROPERTIES>() };
    props.Wnode.BufferSize = buf.len() as u32;
    props.Wnode.Guid = SystemTraceControlGuid;
    props.Wnode.Flags = WNODE_FLAG_TRACED_GUID;
    props.Wnode.ClientContext = 1; // QPC timestamps
    props.BufferSize = 64; // KB per buffer
    props.MinimumBuffers = 4;
    props.MaximumBuffers = 16;
    props.FlushTimer = 1; // match 1 Hz sampler tick
    props.LogFileMode = EVENT_TRACE_REAL_TIME_MODE | EVENT_TRACE_SYSTEM_LOGGER_MODE;
    props.EnableFlags = EVENT_TRACE_FLAG_DISK_IO | EVENT_TRACE_FLAG_NETWORK_TCPIP;
    props.LoggerNameOffset = props_sz as u32;

    unsafe {
        ptr::copy_nonoverlapping(
            name_w.as_ptr().cast::<u8>(),
            buf.as_mut_ptr().add(props_sz),
            name_bytes,
        );
    }
    buf
}

fn stop_session(handle: CONTROLTRACE_HANDLE, name_w: &[u16]) {
    let mut buf = build_properties_buf(name_w);
    let _ = unsafe {
        ControlTraceW(
            handle,
            PCWSTR(name_w.as_ptr()),
            buf.as_mut_ptr().cast::<EVENT_TRACE_PROPERTIES>(),
            EVENT_TRACE_CONTROL_STOP,
        )
    };
}

fn run_consumer(totals: Arc<Mutex<EtwTotals>>) {
    let mut name_w = to_wide_null(SESSION_NAME);
    let ctx = Box::into_raw(Box::new(TraceContext { totals }));

    let mut logfile = EVENT_TRACE_LOGFILEW::default();
    logfile.LoggerName = PWSTR(name_w.as_mut_ptr());
    logfile.Anonymous1.ProcessTraceMode =
        PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD;
    logfile.Anonymous2.EventRecordCallback = Some(on_event_record);
    logfile.Context = ctx.cast();

    let trace_handle = unsafe { OpenTraceW(&mut logfile) };
    if trace_handle.Value != u64::MAX {
        let mut handles = [trace_handle];
        let _ = unsafe { ProcessTrace(&mut handles, None, None) };
        let _ = unsafe { CloseTrace(trace_handle) };
    }

    unsafe {
        drop(Box::from_raw(ctx));
    }
}

unsafe extern "system" fn on_event_record(record: *mut EVENT_RECORD) {
    if record.is_null() {
        return;
    }
    let rec = unsafe { &*record };
    if rec.UserContext.is_null() || rec.UserData.is_null() || rec.UserDataLength == 0 {
        return;
    }

    let g = rec.EventHeader.ProviderId;
    let provider = Guid::from_fields(g.data1, g.data2, g.data3, g.data4);
    let opcode = rec.EventHeader.EventDescriptor.Opcode;
    let payload = unsafe {
        std::slice::from_raw_parts(rec.UserData.cast::<u8>(), rec.UserDataLength as usize)
    };

    let Some(parsed) = parse_record(provider, opcode, payload) else {
        return;
    };

    let ctx = unsafe { &*rec.UserContext.cast::<TraceContext>() };
    let Ok(mut totals) = ctx.totals.lock() else {
        return;
    };

    match parsed {
        ParsedEvent::DiskIo { issuing_tid, bytes } => {
            let pid = match totals.tid_to_pid.get(&issuing_tid).copied() {
                Some(pid) => pid,
                None => {
                    let resolved = resolve_pid_from_tid(issuing_tid);
                    if resolved != 0 {
                        if totals.tid_to_pid.len() > 8192 {
                            totals.tid_to_pid.clear();
                        }
                        totals.tid_to_pid.insert(issuing_tid, resolved);
                    }
                    resolved
                }
            };
            if pid != 0 {
                *totals.disk_by_pid.entry(pid).or_insert(0) += bytes;
            }
        }
        ParsedEvent::NetIo { pid, proto, local_port, bytes } => {
            *totals.net_by_pid.entry(pid).or_insert(0) += bytes;
            *totals.net_by_port.entry(PortKey { pid, proto, local_port }).or_insert(0) += bytes;
        }
    }
}

fn resolve_pid_from_tid(tid: u32) -> u32 {
    if tid == 0 {
        return 0;
    }
    let Ok(handle) = (unsafe { OpenThread(THREAD_QUERY_LIMITED_INFORMATION, false, tid) }) else {
        return 0;
    };
    let pid = unsafe { GetProcessIdOfThread(handle) };
    unsafe {
        let _ = CloseHandle(handle);
    }
    pid
}

fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ParsedEvent {
    DiskIo { issuing_tid: u32, bytes: u64 },
    NetIo { pid: u32, proto: NetProto, local_port: u16, bytes: u64 },
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

impl Guid {
    const fn from_fields(d1: u32, d2: u16, d3: u16, d4: [u8; 8]) -> Self {
        Self { data1: d1, data2: d2, data3: d3, data4: d4 }
    }

    fn eq(self, other: Self) -> bool {
        self.data1 == other.data1
            && self.data2 == other.data2
            && self.data3 == other.data3
            && self.data4 == other.data4
    }
}

// DiskIo: {3d6fa8d4-fe05-11d0-9dda-00c04fd7ba7c}
const DISK_IO_GUID: Guid = Guid::from_fields(
    0x3d6f_a8d4,
    0xfe05,
    0x11d0,
    [0x9d, 0xda, 0x00, 0xc0, 0x4f, 0xd7, 0xba, 0x7c],
);
// TcpIp:  {9a280ac0-c8e0-11d1-84e2-00c04fb998a2}
const TCPIP_GUID: Guid = Guid::from_fields(
    0x9a28_0ac0,
    0xc8e0,
    0x11d1,
    [0x84, 0xe2, 0x00, 0xc0, 0x4f, 0xb9, 0x98, 0xa2],
);
// UdpIp:  {bf3a50c5-a9c9-4988-a005-2df0b7c80f80}
const UDPIP_GUID: Guid = Guid::from_fields(
    0xbf3a_50c5,
    0xa9c9,
    0x4988,
    [0xa0, 0x05, 0x2d, 0xf0, 0xb7, 0xc8, 0x0f, 0x80],
);

const OPCODE_DISK_READ: u8 = 10;
const OPCODE_DISK_WRITE: u8 = 11;
const OPCODE_SEND_V4: u8 = 10;
const OPCODE_RECV_V4: u8 = 11;
const OPCODE_RETRANS_V4: u8 = 14;
const OPCODE_SEND_V6: u8 = 26;
const OPCODE_RECV_V6: u8 = 27;
const OPCODE_RETRANS_V6: u8 = 30;

fn parse_record(provider: Guid, opcode: u8, payload: &[u8]) -> Option<ParsedEvent> {
    if provider.eq(DISK_IO_GUID) {
        return parse_disk_io(opcode, payload);
    }
    if provider.eq(TCPIP_GUID) {
        return parse_net_io(NetProto::Tcp, opcode, payload);
    }
    if provider.eq(UDPIP_GUID) {
        return parse_net_io(NetProto::Udp, opcode, payload);
    }
    None
}

fn parse_disk_io(opcode: u8, buf: &[u8]) -> Option<ParsedEvent> {
    if opcode != OPCODE_DISK_READ && opcode != OPCODE_DISK_WRITE {
        return None;
    }
    let tid_off = 32 + 2 * size_of::<usize>();
    if buf.len() < tid_off + 4 {
        return None;
    }
    let bytes = read_u32_le(buf, 8)? as u64;
    let issuing_tid = read_u32_le(buf, tid_off)?;
    (bytes > 0).then_some(ParsedEvent::DiskIo { issuing_tid, bytes })
}

fn parse_net_io(proto: NetProto, opcode: u8, buf: &[u8]) -> Option<ParsedEvent> {
    let (is_v6, is_send) = match opcode {
        OPCODE_SEND_V4 | OPCODE_RETRANS_V4 => (false, true),
        OPCODE_RECV_V4 => (false, false),
        OPCODE_SEND_V6 | OPCODE_RETRANS_V6 => (true, true),
        OPCODE_RECV_V6 => (true, false),
        _ => return None,
    };

    let (dport_off, sport_off) = if is_v6 { (40, 42) } else { (16, 18) };
    if buf.len() < sport_off + 2 {
        return None;
    }

    let pid = read_u32_le(buf, 0)?;
    let bytes = read_u32_le(buf, 4)? as u64;
    if bytes == 0 {
        return None;
    }

    let port_off = if is_send { sport_off } else { dport_off };
    let local_port = read_u16_be(buf, port_off)?;
    Some(ParsedEvent::NetIo { pid, proto, local_port, bytes })
}

fn read_u32_le(buf: &[u8], off: usize) -> Option<u32> {
    let bytes: [u8; 4] = buf.get(off..off + 4)?.try_into().ok()?;
    Some(u32::from_le_bytes(bytes))
}

fn read_u16_be(buf: &[u8], off: usize) -> Option<u16> {
    let bytes: [u8; 2] = buf.get(off..off + 2)?.try_into().ok()?;
    Some(u16::from_be_bytes(bytes))
}

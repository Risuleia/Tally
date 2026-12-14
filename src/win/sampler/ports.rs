use std::collections::{BTreeSet, HashMap};
use std::ffi::c_void;
use std::ptr;

use super::etw::NetProto;

const AF_INET: u32 = 2;
const AF_INET6: u32 = 23;
const ERROR_SUCCESS: u32 = 0;
const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
const TCP_TABLE_OWNER_PID_ALL: u32 = 5;
const UDP_TABLE_OWNER_PID: u32 = 1;
const MIB_TCP_STATE_LISTEN: u32 = 2;

#[link(name = "iphlpapi")]
unsafe extern "system" {
    fn GetExtendedTcpTable(
        tcp_table: *mut c_void,
        size: *mut u32,
        order: i32,
        af: u32,
        table_class: u32,
        reserved: u32,
    ) -> u32;

    fn GetExtendedUdpTable(
        udp_table: *mut c_void,
        size: *mut u32,
        order: i32,
        af: u32,
        table_class: u32,
        reserved: u32,
    ) -> u32;
}

#[repr(C)]
#[derive(Clone, Copy)]
struct MibTcpRowOwnerPid {
    state: u32,
    local_addr: u32,
    local_port: u32,
    remote_addr: u32,
    remote_port: u32,
    owning_pid: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct MibTcp6RowOwnerPid {
    local_addr: [u8; 16],
    local_scope_id: u32,
    local_port: u32,
    remote_addr: [u8; 16],
    remote_scope_id: u32,
    remote_port: u32,
    state: u32,
    owning_pid: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct MibUdpRowOwnerPid {
    local_addr: u32,
    local_port: u32,
    owning_pid: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct MibUdp6RowOwnerPid {
    local_addr: [u8; 16],
    local_scope_id: u32,
    local_port: u32,
    owning_pid: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SocketEntry {
    pub local_port: u16,
    pub proto: NetProto,
    pub listening: bool,
}

#[derive(Default)]
pub(super) struct PortScanner {
    tcp4_buf: Vec<u8>,
    tcp6_buf: Vec<u8>,
    udp4_buf: Vec<u8>,
    udp6_buf: Vec<u8>,
    dedup: HashMap<u32, BTreeSet<SocketEntry>>,
}

impl PortScanner {
    pub(super) fn new() -> Self {
        Self::default()
    }

    pub(super) fn sample(&mut self, out: &mut HashMap<u32, Vec<SocketEntry>>) {
        out.clear();
        for set in self.dedup.values_mut() {
            set.clear();
        }

        if query_tcp_table(&mut self.tcp4_buf, AF_INET) {
            for_each_row::<MibTcpRowOwnerPid>(&self.tcp4_buf, |row| {
                let port = decode_port(row.local_port);
                if row.owning_pid != 0 && port != 0 {
                    self.dedup.entry(row.owning_pid).or_default().insert(SocketEntry {
                        local_port: port,
                        proto: NetProto::Tcp,
                        listening: row.state == MIB_TCP_STATE_LISTEN,
                    });
                }
            });
        }

        if query_tcp_table(&mut self.tcp6_buf, AF_INET6) {
            for_each_row::<MibTcp6RowOwnerPid>(&self.tcp6_buf, |row| {
                let port = decode_port(row.local_port);
                if row.owning_pid != 0 && port != 0 {
                    self.dedup.entry(row.owning_pid).or_default().insert(SocketEntry {
                        local_port: port,
                        proto: NetProto::Tcp,
                        listening: row.state == MIB_TCP_STATE_LISTEN,
                    });
                }
            });
        }

        if query_udp_table(&mut self.udp4_buf, AF_INET) {
            for_each_row::<MibUdpRowOwnerPid>(&self.udp4_buf, |row| {
                let port = decode_port(row.local_port);
                if row.owning_pid != 0 && port != 0 {
                    self.dedup.entry(row.owning_pid).or_default().insert(SocketEntry {
                        local_port: port,
                        proto: NetProto::Udp,
                        listening: true,
                    });
                }
            });
        }

        if query_udp_table(&mut self.udp6_buf, AF_INET6) {
            for_each_row::<MibUdp6RowOwnerPid>(&self.udp6_buf, |row| {
                let port = decode_port(row.local_port);
                if row.owning_pid != 0 && port != 0 {
                    self.dedup.entry(row.owning_pid).or_default().insert(SocketEntry {
                        local_port: port,
                        proto: NetProto::Udp,
                        listening: true,
                    });
                }
            });
        }

        self.dedup.retain(|_, set| !set.is_empty());
        for (&pid, set) in &self.dedup {
            let mut entries: Vec<SocketEntry> = set.iter().copied().collect();
            entries.sort_by_key(|e| (!e.listening, e.local_port, e.proto as u8));
            out.insert(pid, entries);
        }
    }
}

fn query_tcp_table(buf: &mut Vec<u8>, af: u32) -> bool {
    let mut size = buf.len() as u32;
    for _ in 0..3 {
        let ptr = if buf.is_empty() { ptr::null_mut() } else { buf.as_mut_ptr().cast() };
        let rc = unsafe { GetExtendedTcpTable(ptr, &mut size, 0, af, TCP_TABLE_OWNER_PID_ALL, 0) };
        if rc == ERROR_SUCCESS {
            return size >= 4;
        }
        if rc != ERROR_INSUFFICIENT_BUFFER {
            return false;
        }
        buf.resize((size as usize) + 1024, 0);
        size = buf.len() as u32;
    }
    false
}

fn query_udp_table(buf: &mut Vec<u8>, af: u32) -> bool {
    let mut size = buf.len() as u32;
    for _ in 0..3 {
        let ptr = if buf.is_empty() { ptr::null_mut() } else { buf.as_mut_ptr().cast() };
        let rc = unsafe { GetExtendedUdpTable(ptr, &mut size, 0, af, UDP_TABLE_OWNER_PID, 0) };
        if rc == ERROR_SUCCESS {
            return size >= 4;
        }
        if rc != ERROR_INSUFFICIENT_BUFFER {
            return false;
        }
        buf.resize((size as usize) + 1024, 0);
        size = buf.len() as u32;
    }
    false
}

fn for_each_row<T: Copy>(buf: &[u8], mut f: impl FnMut(T)) {
    if buf.len() < 4 {
        return;
    }
    let count = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]) as usize;
    let row_sz = size_of::<T>();
    let base = 4usize; // dwNumEntries is a u32 immediately followed by tightly packed rows
    let max_rows = (buf.len().saturating_sub(base)) / row_sz;
    for i in 0..count.min(max_rows) {
        let row = unsafe { ptr::read_unaligned(buf.as_ptr().add(base + i * row_sz).cast::<T>()) };
        f(row);
    }
}

// iphlpapi stores the 16-bit port in network byte order inside the low word of a u32
fn decode_port(raw: u32) -> u16 {
    u16::from_be((raw & 0xFFFF) as u16)
}

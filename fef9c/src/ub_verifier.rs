use std::collections::HashMap;
use serde::Serialize;

pub type AllocId = u64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Provenance { pub alloc_id: AllocId, pub offset: usize }

#[derive(Debug, Clone)]
pub struct Allocation { pub id: AllocId, pub size: usize, pub align: usize, pub bytes: Vec<u8>, pub init: Vec<bool>, pub alive: bool }

#[derive(Debug, Clone, Serialize)]
pub struct UbDiagnostic {
    pub code: &'static str, pub stage: &'static str, pub severity: &'static str,
    pub message: String, pub alloc_id: AllocId, pub offset: usize, pub access_len: usize,
}

pub struct UbVerifier { next_id: AllocId, allocations: HashMap<AllocId, Allocation>, diagnostics: Vec<UbDiagnostic> }

impl UbVerifier {
    pub fn new() -> Self { Self { next_id: 1, allocations: HashMap::new(), diagnostics: Vec::new() } }
    pub fn alloc(&mut self, size: usize, align: usize) -> Provenance {
        let id = self.next_id; self.next_id += 1;
        self.allocations.insert(id, Allocation { id, size, align: align.max(1), bytes: vec![0; size], init: vec![false; size], alive: true });
        Provenance { alloc_id: id, offset: 0 }
    }
    pub fn write(&mut self, ptr: Provenance, data: &[u8]) -> Result<(), UbDiagnostic> {
        self.check(ptr, data.len(), false)?;
        let a = self.allocations.get_mut(&ptr.alloc_id).unwrap();
        for (i, &b) in data.iter().enumerate() { a.bytes[ptr.offset + i] = b; a.init[ptr.offset + i] = true; }
        Ok(())
    }
    pub fn read(&mut self, ptr: Provenance, len: usize) -> Result<Vec<u8>, UbDiagnostic> {
        self.check(ptr, len, true)?;
        let a = self.allocations.get(&ptr.alloc_id).unwrap();
        Ok(a.bytes[ptr.offset..ptr.offset + len].to_vec())
    }
    fn check(&mut self, ptr: Provenance, len: usize, req_init: bool) -> Result<(), UbDiagnostic> {
        let Some(a) = self.allocations.get(&ptr.alloc_id) else { return Err(self.emit("E0701", "Dangling pointer", ptr, len)); };
        if !a.alive { return Err(self.emit("E0701", "Use-after-free detected", ptr, len)); }
        if ptr.offset + len > a.size { return Err(self.emit("E0702", "Out-of-bounds access", ptr, len)); }
        if req_init {
            for i in 0..len {
                if !a.init[ptr.offset + i] {
                    let msg = format!("Read of uninitialized memory at offset {}", ptr.offset + i);
                    return Err(self.emit("E0703", &msg, ptr, len));
                }
            }
        }
        Ok(())
    }
    fn emit(&mut self, code: &'static str, msg: &str, ptr: Provenance, len: usize) -> UbDiagnostic {
        let d = UbDiagnostic { code, stage: "ub_verifier", severity: "error", message: msg.into(), alloc_id: ptr.alloc_id, offset: ptr.offset, access_len: len };
        self.diagnostics.push(d.clone()); d
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum BorrowKind { Shared, Exclusive }

#[derive(Debug, Clone, Copy, Serialize)]
pub struct ActiveBorrow { pub borrow_id: u64, pub alloc_id: AllocId, pub start: usize, pub end: usize, pub kind: BorrowKind }

impl ActiveBorrow { pub fn overlaps(&self, s: usize, e: usize) -> bool { self.start < e && s < self.end } }

pub struct UbVerifierV2 { next_alloc: AllocId, next_borrow: u64, allocations: HashMap<AllocId, Allocation>, borrows: Vec<ActiveBorrow> }

impl UbVerifierV2 {
    pub fn new() -> Self { Self { next_alloc: 1, next_borrow: 1, allocations: HashMap::new(), borrows: Vec::new() } }
    pub fn alloc(&mut self, size: usize, align: usize) -> Provenance {
        let id = self.next_alloc; self.next_alloc += 1;
        self.allocations.insert(id, Allocation { id, size, align: align.max(1), bytes: vec![0; size], init: vec![false; size], alive: true });
        Provenance { alloc_id: id, offset: 0 }
    }
    pub fn acquire_borrow(&mut self, ptr: Provenance, len: usize, kind: BorrowKind) -> Result<u64, UbDiagnostic> {
        let (start, end) = (ptr.offset, ptr.offset + len);
        for ex in &self.borrows {
            if ex.alloc_id == ptr.alloc_id && ex.overlaps(start, end) && matches!((ex.kind, kind), (BorrowKind::Exclusive, _) | (_, BorrowKind::Exclusive)) {
                return Err(UbDiagnostic {
                    code: "E0704", stage: "ub_verifier", severity: "error",
                    message: format!("Aliasing violation: {:?} [{start}..{end}] overlaps {:?} [{}..{}]", kind, ex.kind, ex.start, ex.end),
                    alloc_id: ptr.alloc_id, offset: start, access_len: len,
                });
            }
        }
        let id = self.next_borrow; self.next_borrow += 1;
        self.borrows.push(ActiveBorrow { borrow_id: id, alloc_id: ptr.alloc_id, start, end, kind });
        Ok(id)
    }
    pub fn check_aligned_mmio_read(&mut self, addr: usize, len: usize, align: usize) -> Result<(), UbDiagnostic> {
        if !align.is_power_of_two() || addr % align != 0 {
            return Err(UbDiagnostic {
                code: "E0705", stage: "ub_verifier", severity: "error",
                message: format!("Unaligned MMIO read at 0x{:X} (required align {})", addr, align),
                alloc_id: 0, offset: addr, access_len: len,
            });
        }
        Ok(())
    }
}

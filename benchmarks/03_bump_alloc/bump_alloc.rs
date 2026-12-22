fn bench_arena(iters: usize) -> u64 {
    const ARENA_SIZE: usize = 64 * 1024 * 1024;
    let mut buf = vec![0u8; ARENA_SIZE];
    let (mut cursor, mut checksum) = (0usize, 0u64);
    for i in 0..iters {
        let size = 16 + ((i * 31) % 240);
        let mut aligned = (cursor + 15) & !15;
        if aligned + size > ARENA_SIZE { aligned = 0; }
        buf[aligned] = (i & 0xFF) as u8;
        checksum = checksum.wrapping_add(buf[aligned] as u64);
        cursor = aligned + size;
    }
    checksum
}
fn main() { println!("{}", bench_arena(1_000_000)); }

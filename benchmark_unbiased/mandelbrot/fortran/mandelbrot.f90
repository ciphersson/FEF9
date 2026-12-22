program mandelbrot
    use iso_fortran_env, only: int8, int32, int64, real64
    implicit none
    integer, parameter :: W = 2000, H = 2000, MAX_ITER = 50
    integer, parameter :: HEADER_LEN = 13
    integer, parameter :: ROW_BYTES = W / 8
    integer, parameter :: TOTAL_BYTES = HEADER_LEN + H * ROW_BYTES
    integer(int8), allocatable :: buf(:)
    character(len=512) :: out_path
    character(len=13) :: header
    integer :: x, y, iter, bit_num, pos, byte_acc, i, argc, unit_num
    real(real64) :: cr, ci, zr, zi, tr, ti
    integer(int64) :: hv, prime, bv

    argc = command_argument_count()
    if (argc >= 1) then
        call get_command_argument(1, out_path)
    else
        out_path = "out.pbm"
    end if

    allocate(buf(TOTAL_BYTES))
    header = "P4" // achar(10) // "2000 2000" // achar(10)
    do i = 1, HEADER_LEN
        buf(i) = int(iachar(header(i:i)), int8)
    end do

    pos = HEADER_LEN + 1
    do y = 0, H - 1
        ci = (2.0_real64 * real(y, real64)) / real(H, real64) - 1.0_real64
        byte_acc = 0
        bit_num = 0
        do x = 0, W - 1
            cr = (2.0_real64 * real(x, real64)) / real(W, real64) - 1.5_real64
            zr = 0.0_real64
            zi = 0.0_real64
            tr = 0.0_real64
            ti = 0.0_real64
            iter = 0
            do while (iter < MAX_ITER .and. tr + ti <= 4.0_real64)
                zi = 2.0_real64 * zr * zi + ci
                zr = tr - ti + cr
                tr = zr * zr
                ti = zi * zi
                iter = iter + 1
            end do
            byte_acc = ishft(byte_acc, 1)
            if (tr + ti <= 4.0_real64) then
                byte_acc = ior(byte_acc, 1)
            end if
            bit_num = bit_num + 1
            if (bit_num == 8) then
                if (byte_acc > 127) then
                    buf(pos) = int(byte_acc - 256, int8)
                else
                    buf(pos) = int(byte_acc, int8)
                end if
                pos = pos + 1
                byte_acc = 0
                bit_num = 0
            end if
        end do
    end do

    open(newunit=unit_num, file=trim(out_path), access="stream", form="unformatted", &
         status="replace", action="write")
    write(unit_num) buf
    close(unit_num)

    ! 64-bit FNV-1a using two's complement bit patterns
    ! offset = 0xcbf29ce484222325 = -3750763034362895579 (signed int64)
    ! prime  = 0x00000100000001b3 = 1099511628211 (signed int64)
    hv = -3750763034362895579_int64
    prime = 1099511628211_int64
    do i = 1, TOTAL_BYTES
        bv = iand(int(buf(i), int64), 255_int64)
        hv = ieor(hv, bv)
        hv = mul_u64_wrap(hv, prime)
    end do

    call print_u64(hv)
    deallocate(buf)

contains
    function mul_u64_wrap(a, b) result(res)
        integer(int64), intent(in) :: a, b
        integer(int64) :: res
        ! Standard two's complement 64-bit multiplication via 32-bit limbs (no signed overflow UB)
        integer(int64), parameter :: mask32 = 4294967295_int64
        integer(int64) :: a_lo, a_hi, b_lo, b_hi, lo, mid
        a_lo = iand(a, mask32)
        a_hi = iand(ishft(a, -32), mask32)
        b_lo = iand(b, mask32)
        b_hi = iand(ishft(b, -32), mask32)
        lo = a_lo * b_lo
        mid = iand(ishft(lo, -32), mask32) + iand(a_lo * b_hi, mask32) + iand(a_hi * b_lo, mask32)
        res = ior(iand(lo, mask32), ishft(iand(mid, mask32), 32))
    end function

    subroutine print_u64(val)
        integer(int64), intent(in) :: val
        character(len=20) :: s
        integer(int64) :: cur, q, r
        integer :: idx
        if (val == 0_int64) then
            write(*, '(A)') "0"
            return
        end if
        cur = val
        idx = 20
        do while (cur /= 0_int64)
            call divmod_u64_10(cur, q, r)
            s(idx:idx) = achar(iachar('0') + int(r))
            idx = idx - 1
            cur = q
        end do
        write(*, '(A)') s(idx+1:20)
    end subroutine

    subroutine divmod_u64_10(x, q, r)
        integer(int64), intent(in) :: x
        integer(int64), intent(out) :: q, r
        integer(int64) :: half, rem_half, t
        half = ishft(x, -1)
        q = half / 5_int64
        rem_half = mod(half, 5_int64)
        t = rem_half * 2_int64 + iand(x, 1_int64)
        if (t >= 10_int64) then
            q = q + 1_int64
            r = t - 10_int64
        else
            r = t
        end if
    end subroutine
end program mandelbrot

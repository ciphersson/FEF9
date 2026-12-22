program file_word_count
    use iso_fortran_env, only: int8, int32, int64
    implicit none

    integer, parameter :: TABLE_CAP = 65536
    integer, parameter :: TABLE_MASK = TABLE_CAP - 1

    integer(int8), allocatable :: buf(:)
    integer(int32), allocatable :: slot_start(:), slot_len(:), order(:)
    integer(int64), allocatable :: slot_count(:), slot_hash(:)
    character(len=512) :: path
    integer :: argc, unit_num, ios, i, start, wlen, used, limit
    integer(int64) :: fsize, h
    integer(int8) :: c

    argc = command_argument_count()
    if (argc >= 1) then
        call get_command_argument(1, path)
    else
        path = "word_count_100mb.txt"
    end if

    inquire(file=trim(path), size=fsize)
    if (fsize < 0_int64) then
        write(*, '(A)') "Failed to stat file"
        stop 1
    end if
    allocate(buf(max(1_int64, fsize)))
    if (fsize > 0_int64) then
        open(newunit=unit_num, file=trim(path), access="stream", form="unformatted", &
             status="old", action="read", iostat=ios)
        if (ios /= 0) stop 1
        read(unit_num) buf(1:fsize)
        close(unit_num)
    end if

    allocate(slot_start(0:TABLE_MASK))
    allocate(slot_len(0:TABLE_MASK))
    allocate(slot_count(0:TABLE_MASK))
    allocate(slot_hash(0:TABLE_MASK))
    slot_len = 0
    slot_count = 0_int64
    slot_hash = 0_int64

    ! Fold ASCII uppercase to lowercase in place and insert into open-addressed hash table
    start = -1
    h = -3750763034362895579_int64
    do i = 1, int(fsize)
        c = buf(i)
        if (c >= 65_int8 .and. c <= 90_int8) then
            c = c + 32_int8
            buf(i) = c
        end if
        if (c >= 97_int8 .and. c <= 122_int8) then
            if (start == -1) then
                start = i
                h = -3750763034362895579_int64
            end if
            h = mul_u64_wrap(ieor(h, int(c, int64)), 1099511628211_int64)
        else if (start /= -1) then
            wlen = i - start
            call table_inc(start, wlen, h)
            start = -1
        end if
    end do
    if (start /= -1) then
        wlen = int(fsize) - start + 1
        call table_inc(start, wlen, h)
    end if

    allocate(order(TABLE_CAP))
    used = 0
    do i = 0, TABLE_MASK
        if (slot_len(i) > 0) then
            used = used + 1
            order(used) = i
        end if
    end do

    if (used > 1) call quicksort(order, 1, used)

    limit = min(100, used)
    do i = 1, limit
        call print_entry(order(i))
    end do

    deallocate(buf, slot_start, slot_len, slot_count, slot_hash, order)

contains
    function mul_u64_wrap(a, b) result(res)
        integer(int64), intent(in) :: a, b
        integer(int64) :: res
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

    logical function words_equal(s1, l1, s2, l2)
        integer, intent(in) :: s1, l1, s2, l2
        integer :: k
        if (l1 /= l2) then
            words_equal = .false.
            return
        end if
        do k = 0, l1 - 1
            if (buf(s1 + k) /= buf(s2 + k)) then
                words_equal = .false.
                return
            end if
        end do
        words_equal = .true.
    end function

    subroutine table_inc(s, l, hv)
        integer, intent(in) :: s, l
        integer(int64), intent(in) :: hv
        integer :: idx
        idx = int(iand(hv, int(TABLE_MASK, int64)))
        do
            if (slot_len(idx) == 0) then
                slot_start(idx) = s
                slot_len(idx) = l
                slot_count(idx) = 1_int64
                slot_hash(idx) = hv
                return
            end if
            if (slot_hash(idx) == hv .and. words_equal(slot_start(idx), slot_len(idx), s, l)) then
                slot_count(idx) = slot_count(idx) + 1_int64
                return
            end if
            idx = iand(idx + 1, TABLE_MASK)
        end do
    end subroutine

    logical function entry_less(idx_a, idx_b)
        integer, intent(in) :: idx_a, idx_b
        integer :: la, lb, sa, sb, m, k
        if (slot_count(idx_a) /= slot_count(idx_b)) then
            entry_less = slot_count(idx_a) > slot_count(idx_b)
            return
        end if
        sa = slot_start(idx_a); la = slot_len(idx_a)
        sb = slot_start(idx_b); lb = slot_len(idx_b)
        m = min(la, lb)
        do k = 0, m - 1
            if (buf(sa + k) /= buf(sb + k)) then
                entry_less = buf(sa + k) < buf(sb + k)
                return
            end if
        end do
        entry_less = la < lb
    end function

    recursive subroutine quicksort(arr, lo, hi)
        integer, intent(inout) :: arr(:)
        integer, intent(in) :: lo, hi
        integer :: i, j, pivot, tmp
        if (lo >= hi) return
        pivot = arr((lo + hi) / 2)
        i = lo
        j = hi
        do
            do while (entry_less(arr(i), pivot))
                i = i + 1
            end do
            do while (entry_less(pivot, arr(j)))
                j = j - 1
            end do
            if (i <= j) then
                tmp = arr(i); arr(i) = arr(j); arr(j) = tmp
                i = i + 1
                j = j - 1
            end if
            if (i > j) exit
        end do
        if (lo < j) call quicksort(arr, lo, j)
        if (i < hi) call quicksort(arr, i, hi)
    end subroutine

    subroutine print_entry(idx)
        integer, intent(in) :: idx
        character(len=256) :: w
        integer :: s, l, k
        s = slot_start(idx)
        l = min(slot_len(idx), 256)
        do k = 1, l
            w(k:k) = achar(int(buf(s + k - 1)))
        end do
        write(*, '(A,1X,I0)') w(1:l), slot_count(idx)
    end subroutine
end program file_word_count

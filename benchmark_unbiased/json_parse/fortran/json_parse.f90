program json_parse
    use iso_fortran_env, only: int8, int64
    implicit none

    integer(int8), allocatable :: buf(:)
    integer(int64) :: fsize, pos, record_count, amount_sum
    character(len=512) :: path
    integer :: argc, unit_num, ios
    logical :: ok

    argc = command_argument_count()
    if (argc >= 1) then
        call get_command_argument(1, path)
    else
        path = "json_50mb.json"
    end if

    inquire(file=trim(path), size=fsize)
    if (fsize <= 0_int64) stop 1
    allocate(buf(fsize))
    open(newunit=unit_num, file=trim(path), access="stream", form="unformatted", &
         status="old", action="read", iostat=ios)
    if (ios /= 0) stop 1
    read(unit_num) buf
    close(unit_num)

    pos = 1_int64
    record_count = 0_int64
    amount_sum = 0_int64
    call parse_value(0, .false., .false., 0, ok)
    if (.not. ok) then
        write(*, '(A)') "JSON parse error"
        stop 1
    end if
    write(*, '(A,I0)') "count=", record_count
    write(*, '(A,I0)') "sum=", amount_sum
    deallocate(buf)

contains
    subroutine skip_ws()
        integer(int8) :: c
        do while (pos <= fsize)
            c = buf(pos)
            if (c == 32_int8 .or. c == 9_int8 .or. c == 10_int8 .or. c == 13_int8) then
                pos = pos + 1_int64
            else
                exit
            end if
        end do
    end subroutine

    subroutine parse_string(k_code, ok_out)
        integer, intent(out) :: k_code
        logical, intent(out) :: ok_out
        integer(int64) :: kstart, klen
        integer(int8) :: c
        call skip_ws()
        k_code = 0
        if (pos > fsize .or. buf(pos) /= 34_int8) then
            ok_out = .false.; return
        end if
        pos = pos + 1_int64
        kstart = pos
        do while (pos <= fsize)
            c = buf(pos)
            pos = pos + 1_int64
            if (c == 34_int8) then
                klen = (pos - 1_int64) - kstart
                if (klen == 4_int64) then
                    if (buf(kstart)==109 .and. buf(kstart+1)==101 .and. buf(kstart+2)==116 .and. buf(kstart+3)==97) k_code = 1
                else if (klen == 6_int64) then
                    if (buf(kstart)==110 .and. buf(kstart+1)==101 .and. buf(kstart+2)==115 .and. &
                        buf(kstart+3)==116 .and. buf(kstart+4)==101 .and. buf(kstart+5)==100) then
                        k_code = 2
                    else if (buf(kstart)==97 .and. buf(kstart+1)==109 .and. buf(kstart+2)==111 .and. &
                             buf(kstart+3)==117 .and. buf(kstart+4)==110 .and. buf(kstart+5)==116) then
                        k_code = 3
                    end if
                end if
                ok_out = .true.; return
            end if
            if (c == 92_int8) then
                if (pos > fsize) then
                    ok_out = .false.; return
                end if
                if (buf(pos) == 117_int8) then
                    pos = pos + 5_int64
                else
                    pos = pos + 1_int64
                end if
            end if
        end do
        ok_out = .false.
    end subroutine

    subroutine parse_number(val, ok_out)
        integer(int64), intent(out) :: val
        logical, intent(out) :: ok_out
        logical :: neg
        integer(int8) :: c
        neg = .false.
        val = 0_int64
        if (pos <= fsize .and. buf(pos) == 45_int8) then
            neg = .true.; pos = pos + 1_int64
        end if
        if (pos > fsize) then
            ok_out = .false.; return
        end if
        c = buf(pos)
        if (c == 48_int8) then
            pos = pos + 1_int64
        else if (c >= 49_int8 .and. c <= 57_int8) then
            do while (pos <= fsize)
                c = buf(pos)
                if (c >= 48_int8 .and. c <= 57_int8) then
                    val = val * 10_int64 + int(c - 48_int8, int64)
                    pos = pos + 1_int64
                else
                    exit
                end if
            end do
        else
            ok_out = .false.; return
        end if
        if (pos <= fsize .and. buf(pos) == 46_int8) then
            pos = pos + 1_int64
            do while (pos <= fsize .and. buf(pos) >= 48_int8 .and. buf(pos) <= 57_int8)
                pos = pos + 1_int64
            end do
        end if
        if (pos <= fsize .and. (buf(pos) == 101_int8 .or. buf(pos) == 69_int8)) then
            pos = pos + 1_int64
            if (pos <= fsize .and. (buf(pos) == 43_int8 .or. buf(pos) == 45_int8)) pos = pos + 1_int64
            do while (pos <= fsize .and. buf(pos) >= 48_int8 .and. buf(pos) <= 57_int8)
                pos = pos + 1_int64
            end do
        end if
        if (neg) val = -val
        ok_out = .true.
    end subroutine

    logical function match_lit(lit)
        character(len=*), intent(in) :: lit
        integer :: k, n
        n = len(lit)
        if (pos + n - 1_int64 > fsize) then
            match_lit = .false.; return
        end if
        do k = 1, n
            if (buf(pos + k - 1_int64) /= int(iachar(lit(k:k)), int8)) then
                match_lit = .false.; return
            end if
        end do
        pos = pos + n
        match_lit = .true.
    end function

    recursive subroutine parse_value(depth, in_meta, in_nested, key_code, ok_out)
        integer, intent(in) :: depth, key_code
        logical, intent(in) :: in_meta, in_nested
        logical, intent(out) :: ok_out
        integer(int8) :: c
        integer :: kc
        integer(int64) :: num
        logical :: cm, cn
        call skip_ws()
        if (pos > fsize) then
            ok_out = .false.; return
        end if
        c = buf(pos)
        if (c == 123_int8) then
            pos = pos + 1_int64
            call skip_ws()
            if (pos <= fsize .and. buf(pos) == 125_int8) then
                pos = pos + 1_int64; ok_out = .true.; return
            end if
            do
                call parse_string(kc, ok_out)
                if (.not. ok_out) return
                call skip_ws()
                if (pos > fsize .or. buf(pos) /= 58_int8) then
                    ok_out = .false.; return
                end if
                pos = pos + 1_int64
                cm = (depth == 1 .and. kc == 1) .or. (depth >= 2 .and. in_meta)
                cn = (depth == 2 .and. in_meta .and. kc == 2) .or. (depth >= 3 .and. in_nested)
                call parse_value(depth + 1, cm, cn, kc, ok_out)
                if (.not. ok_out) return
                call skip_ws()
                if (pos > fsize) then
                    ok_out = .false.; return
                end if
                if (buf(pos) == 44_int8) then
                    pos = pos + 1_int64; cycle
                end if
                if (buf(pos) == 125_int8) then
                    pos = pos + 1_int64; ok_out = .true.; return
                end if
                ok_out = .false.; return
            end do
        else if (c == 91_int8) then
            pos = pos + 1_int64
            call skip_ws()
            if (pos <= fsize .and. buf(pos) == 93_int8) then
                pos = pos + 1_int64; ok_out = .true.; return
            end if
            do
                if (depth == 0) record_count = record_count + 1_int64
                call parse_value(depth + 1, .false., .false., 0, ok_out)
                if (.not. ok_out) return
                call skip_ws()
                if (pos > fsize) then
                    ok_out = .false.; return
                end if
                if (buf(pos) == 44_int8) then
                    pos = pos + 1_int64; cycle
                end if
                if (buf(pos) == 93_int8) then
                    pos = pos + 1_int64; ok_out = .true.; return
                end if
                ok_out = .false.; return
            end do
        else if (c == 34_int8) then
            call parse_string(kc, ok_out)
        else if (c == 116_int8) then
            ok_out = match_lit("true")
        else if (c == 102_int8) then
            ok_out = match_lit("false")
        else if (c == 110_int8) then
            ok_out = match_lit("null")
        else if (c == 45_int8 .or. (c >= 48_int8 .and. c <= 57_int8)) then
            call parse_number(num, ok_out)
            if (.not. ok_out) return
            if (depth == 4 .and. in_meta .and. in_nested .and. key_code == 3) then
                amount_sum = amount_sum + num
            end if
        else
            ok_out = .false.
        end if
    end subroutine
end program json_parse

program correctness_traps
    use iso_fortran_env, only: int8, int64
    implicit none
    character(len=512) :: dir, empty_path, utf8_path
    integer(int64) :: a, b, ovf, empty_sz, utf8_sz
    integer(int8), allocatable :: ubuf(:)
    integer :: argc, unit_num, ios
    integer :: idx3
    character(len=8) :: words(5)
    integer :: i, j
    character(len=8) :: tmp

    argc = command_argument_count()
    if (argc >= 1) then
        call get_command_argument(1, dir)
    else
        dir = "inputs"
    end if
    empty_path = trim(dir) // "\empty.txt"
    utf8_path = trim(dir) // "\utf8_sample.txt"

    ! Trap 1: i64 overflow (non-constant via runtime read/volatile equivalent)
    a = 9223372036854775807_int64
    b = 1_int64
    ovf = add_i64(a, b)
    write(*, '(A,I0)') "overflow=", ovf

    ! Trap 2: empty file
    inquire(file=trim(empty_path), size=empty_sz)
    write(*, '(A,I0)') "empty_bytes=", empty_sz

    ! Trap 3: byte vs Unicode string length/indexing
    inquire(file=trim(utf8_path), size=utf8_sz)
    allocate(ubuf(max(1_int64, utf8_sz)))
    if (utf8_sz > 0_int64) then
        open(newunit=unit_num, file=trim(utf8_path), access="stream", form="unformatted", &
             status="old", action="read", iostat=ios)
        if (ios == 0) then
            read(unit_num) ubuf(1:utf8_sz)
            close(unit_num)
        end if
    end if
    idx3 = iand(int(ubuf(4)), 255)
    write(*, '(A,I0,A,Z2.2,A)') "utf8_len=", utf8_sz, " utf8_idx3_byte=0x", idx3, " (default character is byte-indexed)"
    deallocate(ubuf)

    ! Trap 4: sorting mixed-case strings (no stdlib sort in Fortran, manual ASCII sort)
    words = [character(len=8) :: "Banana", "apple", "Cherry", "apricot", "APPLE"]
    do i = 1, 4
        do j = i + 1, 5
            if (words(j) < words(i)) then
                tmp = words(i); words(i) = words(j); words(j) = tmp
            end if
        end do
    end do
    write(*, '(A)', advance="no") "sorted_manual="
    do i = 1, 5
        if (i > 1) write(*, '(A)', advance="no") ","
        write(*, '(A)', advance="no") trim(words(i))
    end do
    write(*, *)

contains
    integer(int64) function add_i64(x, y)
        integer(int64), intent(in) :: x, y
        add_i64 = x + y
    end function
end program correctness_traps

program binary_trees
    use iso_fortran_env, only: int64
    implicit none

    type :: Node
        type(Node), pointer :: left => null()
        type(Node), pointer :: right => null()
    end type Node

    integer, parameter :: min_depth = 4, max_depth = 18, stretch_depth = 19
    type(Node), pointer :: stretch, long_lived, t
    integer :: depth, iterations, i
    integer(int64) :: stretch_check, check, ll_check, total

    total = 0_int64
    stretch => make_tree(stretch_depth)
    stretch_check = check_tree(stretch)
    call free_tree(stretch)
    total = total + stretch_check
    write(*, '(A,I0)') "stretch=", stretch_check

    long_lived => make_tree(max_depth)

    do depth = min_depth, max_depth, 2
        iterations = ishft(1, max_depth - depth + min_depth)
        check = 0_int64
        do i = 1, iterations
            t => make_tree(depth)
            check = check + check_tree(t)
            call free_tree(t)
        end do
        total = total + check
        write(*, '(A,I0,A,I0,A,I0)') "d=", depth, " iter=", iterations, " check=", check
    end do

    ll_check = check_tree(long_lived)
    call free_tree(long_lived)
    total = total + ll_check
    write(*, '(A,I0)') "long_lived=", ll_check
    write(*, '(A,I0)') "total=", total

contains
    recursive function make_tree(d) result(n)
        integer, intent(in) :: d
        type(Node), pointer :: n
        allocate(n)
        if (d > 0) then
            n%left => make_tree(d - 1)
            n%right => make_tree(d - 1)
        else
            n%left => null()
            n%right => null()
        end if
    end function

    recursive function check_tree(n) result(c)
        type(Node), pointer, intent(in) :: n
        integer(int64) :: c
        if (.not. associated(n%left)) then
            c = 1_int64
        else
            c = 1_int64 + check_tree(n%left) + check_tree(n%right)
        end if
    end function

    recursive subroutine free_tree(n)
        type(Node), pointer, intent(inout) :: n
        if (associated(n%left)) then
            call free_tree(n%left)
            call free_tree(n%right)
        end if
        deallocate(n)
    end subroutine
end program binary_trees

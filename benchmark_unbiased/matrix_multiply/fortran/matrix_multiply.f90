program matrix_multiply
    use iso_fortran_env, only: int64, real64
    implicit none
    integer, parameter :: N = 1024
    real(real64), allocatable :: a(:,:), b(:,:), c(:,:)
    integer :: i, j, k
    real(real64) :: a_ik, diag_sum

    allocate(a(N, N), b(N, N), c(N, N))
    c = 0.0_real64

    ! Store transpose in column-major layout so inner loop over j is stride-1
    ! mathematically identical to row-major C(i,j) += A(i,k) * B(k,j)
    do i = 0, N - 1
        do j = 0, N - 1
            a(j + 1, i + 1) = real(mod(i * 131 + j * 17, 100), real64) * 0.01_real64
            b(j + 1, i + 1) = real(mod(i * 19 + j * 97, 100), real64) * 0.01_real64
        end do
    end do

    do i = 1, N
        do k = 1, N
            a_ik = a(k, i)
            do j = 1, N
                c(j, i) = c(j, i) + a_ik * b(j, k)
            end do
        end do
    end do

    diag_sum = 0.0_real64
    do i = 1, N
        diag_sum = diag_sum + c(i, i)
    end do

    write(*, '(A,I0)') "diag_sum_scaled=", int(diag_sum * 1000.0_real64, int64)
    write(*, '(A,I0)') "c00_scaled=", int(c(1, 1) * 1000.0_real64, int64)
    write(*, '(A,I0)') "clast_scaled=", int(c(N, N) * 1000.0_real64, int64)

    deallocate(a, b, c)
end program matrix_multiply

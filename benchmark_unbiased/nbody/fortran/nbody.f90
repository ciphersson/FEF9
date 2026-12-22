program nbody
    implicit none
    integer, parameter :: dp = kind(1.0d0)
    integer, parameter :: n = 5
    real(dp), parameter :: PI = 3.141592653589793d0
    real(dp), parameter :: SOLAR_MASS = 4.0d0 * PI * PI
    real(dp), parameter :: DAYS_PER_YEAR = 365.24d0
    real(dp), parameter :: dt = 0.01d0
    real(dp) :: x(n), y(n), z(n), vx(n), vy(n), vz(n), mass(n)
    integer :: step

    x = [0.0d0, &
         4.84143144246472090d+00, &
         8.34336671824457987d+00, &
         1.28943695621391310d+01, &
         1.53796971148509165d+01]
    y = [0.0d0, &
         -1.16032004402742839d+00, &
         4.12479856412430479d+00, &
         -1.51111514016986312d+01, &
         -2.59193146099879641d+01]
    z = [0.0d0, &
         -1.03622044471123109d-01, &
         -4.03523417114321381d-01, &
         -2.23307578892655734d-01, &
         1.79258772950371181d-01]
    vx = [0.0d0, &
          1.66007664274403694d-03 * DAYS_PER_YEAR, &
          -2.76742510726862411d-03 * DAYS_PER_YEAR, &
          2.96460137564761618d-03 * DAYS_PER_YEAR, &
          2.68067772490389322d-03 * DAYS_PER_YEAR]
    vy = [0.0d0, &
          7.69901118419740425d-03 * DAYS_PER_YEAR, &
          4.99852801234917238d-03 * DAYS_PER_YEAR, &
          2.37847173959480950d-03 * DAYS_PER_YEAR, &
          1.62824170038242295d-03 * DAYS_PER_YEAR]
    vz = [0.0d0, &
          -6.90460016972063023d-05 * DAYS_PER_YEAR, &
          2.30417297573763929d-05 * DAYS_PER_YEAR, &
          -2.96589568540237556d-05 * DAYS_PER_YEAR, &
          -9.51592254519715870d-05 * DAYS_PER_YEAR]
    mass = [SOLAR_MASS, &
            9.54791938424326609d-04 * SOLAR_MASS, &
            2.85885980666130812d-04 * SOLAR_MASS, &
            4.36624404335156298d-05 * SOLAR_MASS, &
            5.15138902046611451d-05 * SOLAR_MASS]

    call offset_momentum()
    write(*, '(F12.9)') energy()
    do step = 1, 5000000
        call advance()
    end do
    write(*, '(F12.9)') energy()

contains
    subroutine offset_momentum()
        real(dp) :: px, py, pz
        integer :: i
        px = 0.0d0; py = 0.0d0; pz = 0.0d0
        do i = 1, n
            px = px + vx(i) * mass(i)
            py = py + vy(i) * mass(i)
            pz = pz + vz(i) * mass(i)
        end do
        vx(1) = -px / SOLAR_MASS
        vy(1) = -py / SOLAR_MASS
        vz(1) = -pz / SOLAR_MASS
    end subroutine

    subroutine advance()
        integer :: i, j
        real(dp) :: dx, dy, dz, dsq, dist, mag
        do i = 1, n
            do j = i + 1, n
                dx = x(i) - x(j)
                dy = y(i) - y(j)
                dz = z(i) - z(j)
                dsq = dx * dx + dy * dy + dz * dz
                dist = sqrt(dsq)
                mag = dt / (dsq * dist)
                vx(i) = vx(i) - dx * mass(j) * mag
                vy(i) = vy(i) - dy * mass(j) * mag
                vz(i) = vz(i) - dz * mass(j) * mag
                vx(j) = vx(j) + dx * mass(i) * mag
                vy(j) = vy(j) + dy * mass(i) * mag
                vz(j) = vz(j) + dz * mass(i) * mag
            end do
        end do
        do i = 1, n
            x(i) = x(i) + dt * vx(i)
            y(i) = y(i) + dt * vy(i)
            z(i) = z(i) + dt * vz(i)
        end do
    end subroutine

    real(dp) function energy()
        integer :: i, j
        real(dp) :: dx, dy, dz, e
        e = 0.0d0
        do i = 1, n
            e = e + 0.5d0 * mass(i) * (vx(i)*vx(i) + vy(i)*vy(i) + vz(i)*vz(i))
            do j = i + 1, n
                dx = x(i) - x(j)
                dy = y(i) - y(j)
                dz = z(i) - z(j)
                e = e - (mass(i) * mass(j)) / sqrt(dx*dx + dy*dy + dz*dz)
            end do
        end do
        energy = e
    end function
end program nbody

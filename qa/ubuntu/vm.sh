#!/bin/bash
# vm.sh <command> <release> …: test machines with a full Ubuntu desktop, in QEMU. A release is its first
# name: noble (24.04), resolute (26.04).
#
#   vm.sh make noble            download the official cloud image and install a desktop in it (10 to 20 minutes)
#   vm.sh start noble           start it, and stay
#   vm.sh ssh noble [command]   run a command in it, as the user of the desktop
#   vm.sh put noble x.deb       install a package in it
#   vm.sh probe noble           let check.py ask its desktop, and log in again
#   vm.sh second noble          give a second person an account, for the check `two_people`
#   vm.sh relogin noble         log out and in again
#   vm.sh stop noble            shut it down
#
# The user is "tester", password "tester"; the second person is "second", password "second". The machines can
# only be reached from this computer. SAMEHANDS_USER says as whom to run a command.
set -e
here=$(cd "$(dirname "$0")" && pwd)
command=$1; name=$2; shift 2
root=${SAMEHANDS_VMS:-$HOME/samehands-vms}; d=$root/$name
case $name in noble) port=2224;; resolute) port=2226;; *) echo "which release is $name?" >&2; exit 2;; esac
key=$root/key
remote=(ssh -q -i "$key" -p "$port" -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o ConnectTimeout=5 "${SAMEHANDS_USER:-tester}@127.0.0.1")

boot() {
    rm -f "$d/qmp.sock"
    # The plain VGA, because the display of virtio-vga stays dark after a sleep.
    exec qemu-system-x86_64 -name "$name" -machine q35,accel=kvm -cpu host -smp 6 -m 5120 \
        -drive "file=$d/disk.qcow2,if=virtio,cache=unsafe" "$@" \
        -netdev "user,id=n0,hostfwd=tcp:127.0.0.1:$port-:22" -device virtio-net-pci,netdev=n0 \
        -device VGA,id=screen,edid=on,xres=1440,yres=900 -device qemu-xhci -device usb-kbd,id=kbd0 -device usb-tablet \
        -display none -qmp "unix:$d/qmp.sock,server=on,wait=off" -serial "file:$d/serial.log"
}

make() {
    mkdir -p "$d"
    [ -f "$key" ] || ssh-keygen -q -t ed25519 -N '' -C samehands-test -f "$key"
    local image=$name-server-cloudimg-amd64.img from=https://cloud-images.ubuntu.com/$name/current terminal=ptyxis
    [ "$name" = noble ] && terminal=gnome-terminal
    cd "$d"
    [ -f "$image" ] || curl -fsSL --retry 3 -o "$image" "$from/$image"
    curl -fsSL "$from/SHA256SUMS" | grep " \*$image\$" | sha256sum -c -
    cp "$image" disk.qcow2
    qemu-img resize -q disk.qcow2 30G
    cat > user-data <<EOD
#cloud-config
hostname: samehands-$name
users:
  - name: tester
    gecos: Tester
    groups: [sudo]
    sudo: "ALL=(ALL) NOPASSWD:ALL"
    shell: /bin/bash
    lock_passwd: false
    plain_text_passwd: tester
    ssh_authorized_keys: ["$(cat "$key.pub")"]
package_update: true
packages: [ubuntu-desktop-minimal, linux-generic, $terminal, gnome-text-editor, nautilus, python3-gi, gir1.2-gtk-4.0, gir1.2-atspi-2.0]
write_files:
  - path: /etc/gdm3/custom.conf
    content: |
      [daemon]
      AutomaticLoginEnable=true
      AutomaticLogin=tester
  - path: /etc/dconf/profile/user
    content: |
      user-db:user
      system-db:local
  - path: /etc/dconf/db/local.d/00-test
    content: |
      [org/gnome/desktop/session]
      idle-delay=uint32 0
      [org/gnome/software]
      download-updates=false
      [com/ubuntu/update-notifier]
      no-show-notifications=true
runcmd:
  - apt-get purge -qy gnome-initial-setup apport update-notifier
  - dconf update
  - chown -R tester:tester /home/tester
  - systemctl set-default graphical.target
  - systemctl disable --now unattended-upgrades apt-daily.timer apt-daily-upgrade.timer || true
  # The desktop has a network of its own; this waits two minutes for the one of the cloud.
  - systemctl mask systemd-networkd-wait-online
  # With the plain VGA, GNOME 46 takes too long for its real-time thread, and the kernel kills it.
  - echo MUTTER_DEBUG_KMS_THREAD_TYPE=user >> /etc/environment
power_state: {mode: poweroff, condition: true}
EOD
    printf 'instance-id: %s-1\nlocal-hostname: samehands-%s\n' "$name" "$name" > meta-data
    cloud-localds seed.iso user-data meta-data
    echo "installing the desktop; the machine shuts down when it is ready"
    boot -drive file=seed.iso,if=virtio,format=raw,readonly=on
}

relogin() {
    local old new
    old=$("${remote[@]}" -n 'pgrep -u tester -o gnome-shell' || true)
    "${remote[@]}" -n 'sudo systemctl restart gdm3'
    for _ in $(seq 40); do
        sleep 1
        new=$("${remote[@]}" -n 'pgrep -u tester -o gnome-shell' || true)
        [ -n "$new" ] && [ "$new" != "$old" ] && sleep 4 && return
    done
    echo "no new desktop came" >&2
    return 1
}

probe() {
    tar -C "$here" -cf - probe@samehands.test | "${remote[@]}" '
        mkdir -p ~/.local/share/gnome-shell/extensions && tar -C ~/.local/share/gnome-shell/extensions -xf -'
    "${remote[@]}" -n '
        export DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/$(id -u)/bus
        old=$(gsettings get org.gnome.shell enabled-extensions) ours="\"probe@samehands.test\""
        case $old in
            *probe@*) exit;;
            *\[\]) new="[$ours]";;
            *) new="${old%]}, $ours]";;
        esac
        gsettings set org.gnome.shell enabled-extensions "$new"'
}

second() {
    "${remote[@]}" -n '
        id second >/dev/null 2>&1 || sudo useradd -m -s /bin/bash -c Second second
        echo second:second | sudo chpasswd 2>/dev/null
        sudo install -d -o second -g second -m 700 /home/second/.ssh
        sudo install -o second -g second -m 600 ~/.ssh/authorized_keys /home/second/.ssh/authorized_keys
        # The login screen asks for the name. Its list of people is sorted by how often each one was there.
        printf "user-db:user\nsystem-db:gdm\nfile-db:/usr/share/gdm/greeter-dconf-defaults\n" |
            sudo tee /etc/dconf/profile/gdm >/dev/null
        sudo mkdir -p /etc/dconf/db/gdm.d
        printf "[org/gnome/login-screen]\ndisable-user-list=true\n" | sudo tee /etc/dconf/db/gdm.d/00-test >/dev/null
        sudo dconf update'
    remote[-1]=second@127.0.0.1
    probe
}

stop() {
    "${remote[@]}" -n 'sudo systemctl poweroff' || true
    for _ in $(seq 90); do
        sleep 1
        pgrep -f "^qemu.*$d/disk.qcow2" >/dev/null || return 0
        # After a sleep QEMU does not notice that the machine has switched itself off.
        if grep -aq 'reboot: Power down' "$d/serial.log"; then
            sleep 3
            pkill -f "^qemu.*$d/disk.qcow2" || true
            return 0
        fi
    done
    echo "$name is still running" >&2
    return 1
}

case $command in
    make) make;;
    start) boot;;
    ssh) exec "${remote[@]}" "$@";;
    put)
        for file in "$@"; do
            "${remote[@]}" 'cat > /tmp/package.deb && sudo apt-get install -qy --reinstall /tmp/package.deb' < "$file" 2>&1 |
                grep -v '^(Reading\|^Get:\|^Selecting' || true
        done;;
    probe) probe; relogin;;
    second) second;;
    relogin) relogin;;
    stop) stop;;
    *) echo "what is $command?" >&2; exit 2;;
esac

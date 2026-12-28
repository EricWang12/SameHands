# Same Hands in a real Ubuntu desktop

Two things live here: `vm.sh` makes test machines with a full Ubuntu desktop, and `check.py` presses keys on their keyboards from outside, as hands would, and looks at what arrives in the apps, what the desktop does, and what the window of Same Hands says.

It needs Linux with KVM. On Windows, WSL 2 has it: use a distribution of its own, so that nothing here touches yours. A machine takes about 10 GB of disk and 5 GB of memory.

```sh
sudo apt install qemu-system-x86 qemu-utils cloud-image-utils openssh-client curl python3
sudo usermod -aG kvm $USER        # then sign in again

qa/ubuntu/vm.sh make noble        # 24.04, or resolute for 26.04; 10 to 20 minutes, and it ends by itself
qa/ubuntu/vm.sh start noble       # stays; go on in another terminal

packaging/linux/build-deb.sh
qa/ubuntu/vm.sh put noble target/package/samehands_*_amd64.deb
qa/ubuntu/vm.sh ssh noble samehands turn-on
qa/ubuntu/vm.sh probe noble       # logs out and in, which a new extension needs anyway
qa/ubuntu/vm.sh second noble      # a second person with an account, for the check `two_people`
qa/ubuntu/check.py noble          # everything, or: check.py noble apps terminals
```

`check.py` says what each check is for at its beginning. After a failure there is a picture of the screen in `~/samehands-vms/noble/<check>.png`, and `-k` goes on with the next one. `GNOME missed that Ctrl came up` is no failure: [24.04 does that by itself](../../docs/linux.md#if-you-cannot-type). Two machines can be checked at the same time. A machine sleeps only once after its start, so later runs skip that check. The machines have no graphics card, and 24.04 gets slow after its first windows, with and without Same Hands: its checks take about twice as long.

The probe is an extension for the test machine only. It lets the checks ask GNOME Shell anything, and with that every other program there too.

## What this does not show

- Real keyboards: Bluetooth, the Fn row of a laptop, an Apple keyboard's own oddities. The machines have a USB and a PS/2 keyboard.
- Real apps, but for a few. The window that the checks type into calls itself Firefox, VS Code or a terminal, so what is checked is what arrives, not what the app makes of it.
- Other keyboard layouts than US, other languages, input methods, several screens.
- A deep sleep on real hardware.
- Whether the right to read keyboards is safe from someone who wants to misuse it. These checks only do what hands do.

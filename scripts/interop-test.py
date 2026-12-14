# Interop test: SendCtrl (test instance) <-> the official localsend-cli, inside a private network
# namespace with one dummy interface, so nothing reaches a real network. Synthetic files only.
#   LOCALSEND_CLI=/path/to/localsend-cli unshare -rn python3 -I scripts/interop-test.py target/debug/sendctrl
import os, pty, subprocess, sys, time, select, shutil, json, hashlib

CLI = os.environ["LOCALSEND_CLI"]  # the official localsend-cli (github.com/localsend/localsend, cli/)
APP = sys.argv[1]
W = "/tmp/sendctrl-interop"
shutil.rmtree(W, ignore_errors=True)
for d in ["app/config", "app/data", "app/cache", "app/recv", "cli/config", "cli/recv", "files/Folder/sub"]:
    os.makedirs(f"{W}/{d}", exist_ok=True)
def sh(c): subprocess.run(c, shell=True, check=True)
sh("ip link set lo up; ip link add d0 type dummy; ip addr add 10.77.0.1/24 dev d0; ip link set d0 up multicast on")
# synthetic files
open(f"{W}/files/hello.txt", "w").write("Hello from SendCtrl\n")
open(f"{W}/files/big.bin", "wb").write(os.urandom(3 * 1024 * 1024 + 123))
open(f"{W}/files/Folder/a.txt", "w").write("a")
open(f"{W}/files/Folder/sub/b.txt", "w").write("bb")
def sha(p): return hashlib.sha256(open(p, "rb").read()).hexdigest()
appenv = dict(os.environ, SENDCTRL_TEST="1", SENDCTRL_TEST_NETNS="1", SENDCTRL_TEST_PORT="53318", SENDCTRL_TEST_MCAST_PORT="53317",
              SENDCTRL_TEST_ALIAS="SendCtrl Test", SENDCTRL_TEST_DEST=f"{W}/app/recv", XDG_CONFIG_HOME=f"{W}/app/config",
              XDG_DATA_HOME=f"{W}/app/data", XDG_CACHE_HOME=f"{W}/app/cache", DBUS_SESSION_BUS_ADDRESS="disabled:", LANG="C")
clienv = dict(os.environ, XDG_CONFIG_HOME=f"{W}/cli/config", LOCALSEND_ALIAS="Official CLI", LOCALSEND_PORT="53317",
              LOCALSEND_DESTINATION=f"{W}/cli/recv", HOME=f"{W}/cli", TERM="xterm", COLUMNS="200", LINES="50")
results = []
def check(name, ok, detail=""):
    results.append((name, ok)); print(("PASS " if ok else "FAIL ") + name + (" -- " + detail if detail else ""), flush=True)

# --- official CLI as receiver, in a pty (it asks Y/N) ---
pid, fd = pty.fork()
if pid == 0:
    os.execve(CLI, [CLI], clienv)
cli_out = b""
def pump(t, want=None, answer=None):
    global cli_out
    end = time.time() + t
    while time.time() < end:
        r, _, _ = select.select([fd], [], [], 0.2)
        if r:
            try: data = os.read(fd, 65536)
            except OSError: return False
            cli_out += data
            if answer and b"Accept" in data or (answer and b"[Y/N" in data) or (answer and b"(Y" in data):
                os.write(fd, answer)
        if want and want in cli_out: return True
    return want is None
pump(3)
# 1. discovery: SendCtrl hears the official CLI (multicast announce/register)
r = subprocess.run([APP, "--headless", "discover", "4"], env=appenv, capture_output=True, text=True, timeout=30)
check("SendCtrl discovers official CLI (multicast)", "Official CLI" in r.stdout, r.stdout.strip().replace("\n", " | ")[:400])
# 2. SendCtrl sends files + folder to official CLI over HTTPS
p = subprocess.Popen([APP, "--headless", "send", "10.77.0.1:53317", f"{W}/files/hello.txt", f"{W}/files/big.bin", f"{W}/files/Folder"], env=appenv, stdout=subprocess.PIPE, text=True)
end = time.time() + 40
while p.poll() is None and time.time() < end:
    pump(0.5, answer=b"y")
out = p.stdout.read()
recv = f"{W}/cli/recv"
got = sorted(os.path.relpath(os.path.join(d, f), recv) for d, _, fs in os.walk(recv) for f in fs)
# (the CLI receiver flattens folders itself: it keeps only the last part of "Folder/sub/b.txt")
ok = p.returncode == 0 and os.path.exists(f"{recv}/big.bin") and sha(f"{recv}/big.bin") == sha(f"{W}/files/big.bin") and any(g.endswith("b.txt") for g in got)
check("SendCtrl -> official: files + folder (HTTPS)", ok, out.strip()[:300] + " got=" + str(got))
# 3. SendCtrl sends a text message to official CLI
p = subprocess.run([APP, "--headless", "send", "10.77.0.1:53317", "text:Hi there https://example.org"], env=appenv, capture_output=True, text=True, timeout=30)
pump(2)
check("SendCtrl -> official: text message", p.returncode == 0 and b"Hi there" in cli_out, p.stdout.strip()[:300])
os.kill(pid, 9); os.waitpid(pid, 0)
open(f"{W}/cli-tui.log", "wb").write(cli_out)

# --- SendCtrl as receiver (auto-accept), official CLI sends headless ---
appenv = dict(appenv, SENDCTRL_TEST_PORT="53317")
clienv = dict(clienv, LOCALSEND_PORT="53319")
rx = subprocess.Popen([APP, "--headless", "receive"], env=appenv, stdout=subprocess.PIPE, text=True)
time.sleep(2)
r = subprocess.run([CLI, "send", "--to", "10.77.0.1", f"{W}/files/hello.txt", f"{W}/files/big.bin", f"{W}/files/Folder"], env=clienv, capture_output=True, text=True, timeout=60)
time.sleep(1)
arecv = f"{W}/app/recv"
ok = os.path.exists(f"{arecv}/big.bin") and sha(f"{arecv}/big.bin") == sha(f"{W}/files/big.bin") and os.path.exists(f"{arecv}/Folder/sub/b.txt")
check("official -> SendCtrl: files + folder (by IP)", ok and r.returncode == 0, (r.stdout + r.stderr).strip()[-300:])
r = subprocess.run([CLI, "send", "--to", "10.77.0.1", "--text", "Message from the official CLI"], env=clienv, capture_output=True, text=True, timeout=60)
time.sleep(1)
r2 = subprocess.run([CLI, "send", "--to", "SendCtrl Test", f"{W}/files/hello.txt"], env=clienv, capture_output=True, text=True, timeout=60)
time.sleep(1)
rx.terminate(); out = rx.stdout.read()
check("official -> SendCtrl: text message", "MESSAGE from Official CLI: Message from the official CLI" in out, (r.stdout + r.stderr).strip()[-200:])
check("official discovers SendCtrl by alias (multicast/register)", r2.returncode == 0 and os.path.exists(f"{arecv}/hello (1).txt"), (r2.stdout + r2.stderr).strip()[-300:])
open(f"{W}/app-receive.log", "w").write(out)

def settings(**kw):
    d = f"{W}/app/config/sendctrl-test"; os.makedirs(d, exist_ok=True)
    f = f"{d}/settings.json"
    j = json.load(open(f)) if os.path.exists(f) else {}
    j.update(kw); json.dump(j, open(f, "w"))
# PIN: the official CLI can't answer a PIN, so it must be refused; a second SendCtrl answers it.
rx = subprocess.Popen([APP, "--headless", "receive"], env=dict(appenv, SENDCTRL_TEST_RECEIVE_PIN="4321"), stdout=subprocess.PIPE, text=True)
time.sleep(2)
r = subprocess.run([CLI, "send", "--to", "10.77.0.1", f"{W}/files/hello.txt"], env=clienv, capture_output=True, text=True, timeout=60)
check("PIN: official CLI is asked for the PIN (401)", r.returncode != 0 and "PIN" in (r.stdout + r.stderr), (r.stdout + r.stderr).strip()[-200:])
benv = dict(appenv, SENDCTRL_TEST_PORT="53320", XDG_CONFIG_HOME=f"{W}/b/config", XDG_DATA_HOME=f"{W}/b/data", SENDCTRL_TEST_ALIAS="Second")
r = subprocess.run([APP, "--headless", "send", "10.77.0.1:53317", f"{W}/files/hello.txt"], env=dict(benv, SENDCTRL_TEST_PIN="4321"), capture_output=True, text=True, timeout=60)
check("PIN: SendCtrl -> SendCtrl with the right PIN", r.returncode == 0 and "PIN NEEDED" in r.stdout, r.stdout.strip()[-200:])
rx.terminate(); rx.wait()
# Plain HTTP (encryption off) receiver
settings(https=False)
rx = subprocess.Popen([APP, "--headless", "receive"], env=appenv, stdout=subprocess.PIPE, text=True)
time.sleep(2)
r = subprocess.run([CLI, "send", "--to", "SendCtrl Test", f"{W}/files/Folder/a.txt"], env=clienv, capture_output=True, text=True, timeout=60)
check("official -> SendCtrl over plain HTTP (encryption off)", r.returncode == 0, (r.stdout + r.stderr).strip()[-200:])
rx.terminate(); rx.wait()
settings(https=True, create_checksums=True)
# Checksums: SendCtrl sends sha256, the official receiver checks it
pid, fd = pty.fork()
if pid == 0:
    os.execve(CLI, [CLI], dict(clienv, LOCALSEND_PORT="53317"))
cli_out = b""
pump(3)
p = subprocess.Popen([APP, "--headless", "send", "10.77.0.1:53317", f"{W}/files/big.bin"], env=dict(appenv, SENDCTRL_TEST_PORT="53318"), stdout=subprocess.PIPE, text=True)
end = time.time() + 40
while p.poll() is None and time.time() < end:
    pump(0.5, answer=b"y")
out = p.stdout.read()
check("SendCtrl -> official with sha256 checksums", p.returncode == 0, out.strip()[-200:])
# Decline on the official side
p = subprocess.Popen([APP, "--headless", "send", "10.77.0.1:53317", f"{W}/files/hello.txt"], env=dict(appenv, SENDCTRL_TEST_PORT="53318"), stdout=subprocess.PIPE, text=True)
end = time.time() + 30
while p.poll() is None and time.time() < end:
    pump(0.5, answer=b"n")
out = p.stdout.read()
check("official declines -> SendCtrl shows Declined", "Declined" in out, out.strip()[-200:])
# Sender cancels halfway (SendCtrl -> official): the official receiver keeps no partial file
subprocess.run(["truncate", "-s", "1500M", f"{W}/files/huge.bin"], check=True)
before = set(os.listdir(f"{W}/cli/recv"))
p = subprocess.Popen([APP, "--headless", "send", "10.77.0.1:53317", f"{W}/files/huge.bin"], env=dict(appenv, SENDCTRL_TEST_PORT="53318", SENDCTRL_TEST_CANCEL_MS="2500"), stdout=subprocess.PIPE, text=True)
end = time.time() + 40
while p.poll() is None and time.time() < end:
    pump(0.3, answer=b"y")
out = p.stdout.read(); pump(2)
after = set(os.listdir(f"{W}/cli/recv")) - before
check("SendCtrl cancels while sending to official", "Cancelled" in out and not any("huge" in a for a in after), out.strip()[-160:] + " new files: " + str(after))
os.kill(pid, 9); os.waitpid(pid, 0)
# Receiver cancels halfway (official -> SendCtrl)
rx = subprocess.Popen([APP, "--headless", "receive"], env=dict(appenv, SENDCTRL_TEST_CANCEL_MS="150"), stdout=subprocess.PIPE, text=True)
time.sleep(2)
r = subprocess.run([CLI, "send", "--to", "10.77.0.1", f"{W}/files/huge.bin"], env=clienv, capture_output=True, text=True, timeout=120)
time.sleep(1); rx.terminate(); out = rx.stdout.read()
left = [f for f in os.listdir(f"{W}/app/recv") if "huge" in f or f.endswith("sendctrl-part")]
check("SendCtrl cancels while receiving from official", "Cancelled" in out and r.returncode != 0 and not left, (r.stdout + r.stderr).strip()[-200:] + " | " + out.strip()[-160:] + " left=" + str(left))
os.remove(f"{W}/files/huge.bin")
print("SUMMARY", sum(1 for _, o in results if o), "/", len(results))

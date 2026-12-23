"""End-to-end tests for real terminal input and JSONL compatibility on Unix."""
import datetime
import fcntl
import json
import os
from pathlib import Path
import pty
import select
import struct
import subprocess
import sys
import tempfile
import termios
import time
import uuid

binary = sys.argv[1] if len(sys.argv)>1 else "target/debug/eko"

class Terminal:
    def __init__(self, *args):
        self.pid, self.fd = pty.fork()
        if not self.pid:
            fcntl.ioctl(1, termios.TIOCSWINSZ, struct.pack("HHHH", 36, 116, 0, 0))
            os.execv(binary, [binary, *args])
        # A second PTY must not keep the first terminal's master open.
        os.set_inheritable(self.fd, False)
        self.read(0.7)

    def read(self, seconds):
        end = time.monotonic() + seconds
        buf = bytearray()
        while time.monotonic() < end:
            if select.select([self.fd], [], [], 0.02)[0]:
                try:
                    chunk = os.read(self.fd, 65536)
                except OSError:
                    break
                if not chunk:
                    break
                buf.extend(chunk)
        self.last = bytes(buf).decode(errors='replace')
        return self.last

    def send(self, text, delay=0.12):
        os.write(self.fd, text.encode())
        return self.read(delay)

    def hangup(self):
        os.close(self.fd)
        for _ in range(100):
            if os.waitpid(self.pid, os.WNOHANG)[0]:
                return
            time.sleep(0.02)
        os.kill(self.pid, 9)
        os.waitpid(self.pid, 0)
        raise AssertionError("Eko stayed alive after closing the terminal")

    def crash(self):
        os.kill(self.pid, 9)
        os.waitpid(self.pid, 0)
        os.close(self.fd)

    def quit(self):
        self.send('/quit\r', 1)
        pid, status = os.waitpid(self.pid, os.WNOHANG)
        if not pid:
            os.kill(self.pid, 15)
            raise AssertionError(self.last[-500:])
        assert status == 0, self.last[-500:]
        os.close(self.fd)

def cli(*args):
    return subprocess.check_output([binary, *args], text=True)

def test(root):
    os.environ['HOME'] = str(root)
    os.environ['EKO_CONFIG_PATH'] = str(root/'config.json')
    today = datetime.date.today()
    folder = root/'Journal'/'eko'
    path = folder/f"{today}.jsonl"
    def records():
        return [json.loads(s) for s in path.read_text().splitlines()]
    def entries():
        return [v for v in records() if v["type"]=="entry"]
    a = Terminal()
    assert 'interstitial' in a.last, a.last[-600:]
    a.send('\r\rfirst practice\r\r\r')
    assert path.exists() and not entries(), a.last[-600:]
    assert cli("dir").strip()==str(folder)
    a.send("hello #One (#one) https://x/#abc\r")
    assert entries()[0]["tags"] == ["one"], a.last[-500:]
    a.send("\x1b[200~こんにちは\nsecond line\x1b[201~\r")
    assert entries()[1]['text']=="こんにちは\nsecond line",entries()
    a.send("\x14e revised\r")
    assert entries()[1]["history"][0]["text"].endswith("line"),entries()
    a.send("\x14llabel\r")
    a.send("k\rside branch\r")
    assert json.loads(cli("read","--json"))[0]["branchCount"]==2
    for r in records():
        if "id" in r:
            assert uuid.UUID(r["id"]).version==7
    for flags in [[],["--all-branches"],["--json"],["--json","--all-branches"]]:
        native = cli("read",*flags)
        if Path("dist/index.js").exists():
            reference = subprocess.check_output(["node","dist/index.js","read",*flags],text=True)
            if "--json" in flags:
                assert json.loads(reference)==json.loads(native)
            else:
                assert native==reference
    a.send("\x14d\r")
    a.send("\x1b")
    assert len(entries())==2
    a.quit()
    print("Passed onboarding, multiline, revision, branch, label, read, delete")
    prev = str(today-datetime.timedelta(days=1))
    old = folder/f"{prev}.jsonl"
    header = records()[0]
    header["date"]=prev
    entry=entries()[0]
    entry["id"]="abcdef01"
    original = json.dumps(header)+"\n"+json.dumps(entry)+"\n"
    old.write_text(original)
    a=Terminal("--dev")
    a.send("/prev\rmust not save\r")
    assert old.read_text()==original
    a.send("/today\rdraft\x12",0.5)
    a.send(" restored\r")
    assert entries()[-1]["text"]=="draft restored",a.last[-500:]
    a.quit()
    print("Passed legacy IDs, past day, dev reload")
    path.write_bytes(path.read_bytes().rstrip())
    a,b=Terminal(),Terminal()
    before=len(entries())
    branches=json.loads(cli("read","--json"))[0]["branchCount"]
    for term,prefix in [(a,'A'),(b,'B')]:
        os.write(term.fd,''.join(f'{prefix}{i}\r' for i in range(12)).encode())
    for _ in range(25):
        a.read(0.05)
        b.read(0.05)
        if len(entries())==before+24:
            break
    assert len(entries())==before+24,len(entries())
    assert json.loads(cli("read","--json"))[0]["branchCount"]==branches
    a.send("\x14e edited")
    b.send("last append\r")
    a.send("\r")
    assert entries()[-1]["text"]=="last append"
    assert entries()[-2]["text"].endswith(" edited")
    b.quit()
    assert json.loads(cli("doctor","--json"))["issues"]==[]
    clean = path.read_bytes()
    path.write_bytes(clean+b'{"broken":')
    a.send("protected draft\r")
    assert path.read_bytes()==clean+b'{"broken":'
    check=subprocess.run([binary,"doctor","--json"],capture_output=True)
    assert check.returncode==2 and json.loads(check.stdout)["issues"][0]["line"]==len(clean.splitlines())+1
    path.write_bytes(clean)
    a.send("\r")
    assert entries()[-1]["text"]=="protected draft"
    a.quit()
    print("Passed concurrent writes, missing newline, corruption and draft recovery")
    a=Terminal()
    a.send("\x1b[200~private\nunsaved 世界\x1b[201~")
    assert "private" not in cli("read","--json","--all-branches")
    a.crash()
    b=Terminal()
    assert "Draft recovered" in b.last, b.last[-600:]
    b.send(" recovered\r")
    assert entries()[-1]["text"]=="private\nunsaved 世界 recovered"
    b.send("\x14e revised")
    b.crash()
    c=Terminal()
    assert "EDITING" in c.last, c.last[-600:]
    c.send("\r")
    item=entries()[-1]
    assert item["text"].endswith(" recovered revised")
    assert item["history"][0]["text"].endswith(" recovered")
    c.send("\x14d\r")
    c.send("\x1b")
    assert "private" not in cli("read","--json","--all-branches")
    c.quit()
    d=Terminal()
    d.send("/trash\r\r")
    assert entries()[-1]==item
    d.quit()
    print("Passed hard exits mid-draft and mid-edit, private trash, and restore after restart")
    before = path.read_bytes()
    owner = Terminal()
    owner.send("overlapping")
    reopened = Terminal()
    assert "overlapping" not in reopened.last
    owner.hangup()
    assert "overlapping" in reopened.read(1.2), reopened.last[-500:]
    reopened.send("\x03")
    reopened.send("manualretry")
    other = Terminal()
    other.send("separate")
    reopened.hangup()
    assert "manualretry" not in other.read(0.7)
    other.send("\x03")
    assert "manualretry" in other.send("/recover\r",0.4), other.last[-500:]
    other.send("\x03")
    other.quit()
    assert path.read_bytes()==before
    print("Passed PTY hangup, overlapping launch, untouched new input, and manual recovery")
    dest=root/"new"
    dest.mkdir()
    (dest/path.name).write_text("collision")
    collision=subprocess.run([binary,"dir","set",dest],capture_output=True)
    assert collision.returncode and old.exists() and path.exists()
    (dest/path.name).unlink()
    (folder/"other.txt").write_text("keep")
    cli("dir","set",dest)
    assert (dest/path.name).exists() and not path.exists() and (folder/"other.txt").exists()
    print("Passed directory collision and migration")

with tempfile.TemporaryDirectory() as tmp:
    test(Path(tmp))

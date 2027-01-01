"""End-to-end tests for real terminal input and JSONL compatibility on Unix."""
import datetime
import fcntl
import json
import os
from pathlib import Path
import pty
import re
import select
import struct
import subprocess
import sys
import tempfile
import termios
import time
import uuid

binary = sys.argv[1] if len(sys.argv)>1 else "target/debug/eko"

def visible(output):
    # Ratatui can split a word across incremental cursor updates.
    return re.sub(r'\x1b\[[0-9;?]*[A-Za-z]', '', output)

class Terminal:
    def __init__(self, *args, cwd=None):
        self.pid, self.fd = pty.fork()
        if not self.pid:
            fcntl.ioctl(1, termios.TIOCSWINSZ, struct.pack("HHHH", 36, 116, 0, 0))
            executable = os.path.abspath(binary)
            if cwd is not None:
                os.chdir(cwd)
            os.execv(executable, [binary, *args])
        # A second PTY must not keep the first terminal's master open.
        os.set_inheritable(self.fd, False)
        if not self.read(0.7):
            self.read(2.0)  # Allow a cold launch after rebuilding.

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
        # EOF can arrive just before the child becomes waitable.
        for _ in range(100):
            pid, status = os.waitpid(self.pid, os.WNOHANG)
            if pid:
                break
            time.sleep(0.01)
        else:
            os.kill(self.pid, 15)
            raise AssertionError(self.last[-500:])
        assert status == 0, self.last[-500:]
        os.close(self.fd)

def cli(*args):
    return subprocess.check_output([binary, *args], text=True)

def test(root):
    os.environ['HOME'] = str(root)
    os.environ['EKO_CONFIG_PATH'] = str(root/'config.json')
    # Keep test journal data off the system clipboard.
    helper = root / ("pbcopy" if sys.platform == "darwin" else "wl-copy")
    helper.write_text('#!/bin/sh\ncat > "$HOME/clipboard"\n')
    helper.chmod(0o755)
    os.environ["PATH"] = str(root) + os.pathsep + os.environ["PATH"]
    clipboard = root / "clipboard"
    today = datetime.date.today()
    folder = root/'Journal'/'eko'
    path = folder/f"{today}.jsonl"
    def records():
        return [json.loads(s) for s in path.read_text().splitlines()]
    def entries():
        return [v for v in records() if v["type"]=="entry"]
    a = Terminal()
    # Reveal Hello, advance to how it works, then finish the slide.
    # Eko owns feed selection and scrolling; it requests button and drag events only.
    assert re.search(r"\x1b\[\?1000h", a.last)
    assert re.search(r"\x1b\[\?1002h", a.last)
    assert re.search(r"\x1b\[\?1006h", a.last)
    assert not re.search(r"\x1b\[\?1003h", a.last)
    assert "Skip" in a.last, a.last[-600:]
    a.send('\r\r')
    files = a.send('\r')
    assert 'JSONL' in visible(files) and 'Folder' not in visible(files)
    preview = a.send('\r')
    assert 'Walked' in visible(preview), preview[-700:]
    a.send('\r')
    a.send('\r\r\r\r\r')
    assert path.exists() and not entries(), a.last[-600:]
    assert cli("dir").strip()==str(folder)
    for slash in ["/", "\x1b[200~/\x1b[201~", "  /", "\u200b/"]:
        assert "/tree" in visible(a.send(slash)), a.last[-500:]
        a.send("\x1b")
        a.send("\x03")
    a.send("hello #One (#one) https://x/#abc\r")
    assert entries()[0]["tags"] == ["one"], a.last[-500:]
    a.send("\x1b[200~こんにちは\nsecond line\x1b[201~\r")
    assert entries()[1]['text']=="こんにちは\nsecond line",entries()
    # Drag selection copies clean source text, without timestamps or wrap breaks.
    a.send("\x1b[<0;13;5M\x1b[<0;18;5m", 0.4)
    assert clipboard.read_text() == "hello", a.last[-500:]
    a.send("\x1b[<0;13;7M\x1b[<0;13;10m", 0.4)
    assert clipboard.read_text() == entries()[1]["text"], a.last[-500:]
    original = path.read_bytes()
    # Copy a multiline entry and another row without changing the draft or branch.
    a.send("draft")
    a.send("\x14c", 0.3)
    assert clipboard.read_text() == entries()[1]["text"], a.last[-500:]
    a.send("\x1b[Ac", 0.3)
    assert clipboard.read_text() == entries()[0]["text"]
    assert path.read_bytes() == original
    a.send("\x1b")
    assert "draft" in visible(a.last), a.last[-500:]
    a.send("\x03")
    other = root/"unrelated"
    other.mkdir()
    reopened = Terminal(cwd=other)
    assert "hello" in visible(reopened.last) and "second" in visible(reopened.last), reopened.last[-600:]
    reopened.quit()
    assert not list(other.iterdir())
    original = path.read_bytes()
    assert "#one (1)" in visible(a.send("/lists:one\r"))
    assert "EDIT ITEM" in visible(a.send("e"))
    a.send(" updated\r")
    lists = folder/"lists.jsonl"
    assert json.loads(lists.read_text())["text"].endswith(" updated")
    info = visible(a.send("i")).replace(" ", "")
    assert "ITEMINFO" in info and entries()[0]["ts"][11:16] in info, info
    a.send("\x1b")
    a.send("d\r")
    assert json.loads(lists.read_text())["removed"]
    assert "LISTTRASH" in visible(a.send("t")).replace(" ", "")
    a.send("\r")
    assert not json.loads(lists.read_text())["removed"]
    a.send("\x1b")
    assert path.read_bytes() == original
    a.send("\x1b")
    assert "LISTS" in visible(a.send("/lists\r"))
    assert "#one (1)" in visible(a.send("one\r"))
    a.send("\r")
    assert "ITEMINFO" in visible(a.send("i")).replace(" ", "")
    a.send("\x1b")
    a.send("\x1b")
    a.send("\x1b")
    assert len(entries()) == 2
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
    for command, title in [("/tree", "TREE"), ("/trash", "TRASH")]:
        assert title in visible(a.send(command + "\r"))
        closed = a.send("\x1b")
        frames = re.findall(r'\x1b\[\?2026h(.*?)\x1b\[\?2026l', closed, re.S)
        # At 116x36 both populated lists span rows 16 through 21.
        assert any("\x1b[16;" in frame and "\x1b[21;" in frame for frame in frames), closed[-500:]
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
    a.send("\x14c")
    assert clipboard.read_text() == entry["text"]
    a.send("\x1b")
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
    a.send("firsthalf")
    assert "firsthalf" in visible(b.read(0.6))
    b.send("secondhalf")
    assert "secondhalf" in visible(a.read(0.6))
    for term in (a,b):
        os.write(term.fd,b"\r")
    a.read(0.3)
    b.read(0.3)
    assert len(entries())==before+1
    assert entries()[-1]["text"]=="firsthalfsecondhalf"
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
    assert "overlapping" in reopened.last
    owner.hangup()
    reopened.send("survives")
    reopened.hangup()
    other=Terminal()
    assert "overlappingsurvives" in other.last, other.last[-500:]
    second=Terminal()
    assert "overlappingsurvives" in second.last
    other.send("\x03")
    second.read(0.6)
    second.send("fresh")
    other.read(0.6)
    other.hangup()
    second.hangup()
    again=Terminal()
    assert "fresh" in again.last and "overlapping" not in again.last
    again.send("\x03")
    again.quit()
    assert path.read_bytes()==before
    print("Passed shared draft typing, clearing, PTY hangup, and overlapping launches")
    a=Terminal()
    a.send("quit")
    a.send("\x1b[H")
    a.send("/")
    a.hangup()
    b=Terminal()
    assert "/quit" in b.last
    b.send("\r")
    assert entries()[-1]["text"]=="/quit"
    b.quit()
    recovery=root/"config.json.recovery"
    (recovery/"writing.json").write_bytes(b'{"broken":')
    c=Terminal()
    assert "Damaged draft" in c.last
    c.send("after damage\r")
    assert entries()[-1]["text"]=="after damage"
    assert any(p.read_bytes()==b'{"broken":' for p in recovery.glob("*.corrupt"))
    c.quit()
    print("Passed literal slash after hangup and damaged snapshot quarantine")
    a,b=Terminal(),Terminal()
    a.send("/he")
    assert "/he" not in visible(b.read(0.3))
    a.send("llo")
    assert "/hello" in visible(b.read(0.5))
    a.hangup()
    b.hangup()
    a,b=Terminal(),Terminal()
    assert "/hello" in a.last and "/hello" in b.last
    a.send("\r")
    assert entries()[-1]["text"]=="/hello"
    b.read(0.4)
    b.send("/ hello")
    # Ratatui may move the cursor across an unchanged blank cell.
    # Check the exact spacing in the entry submitted by the receiving pane.
    assert "/hello" in visible(a.read(0.5)).replace(" ", "")
    a.send("\r")
    assert entries()[-1]["text"]=="/ hello"
    b.read(0.4)
    a.quit()
    b.quit()
    print("Passed slash prose sync in both directions and recovery after hangup")
    dest=root/"new"
    dest.mkdir()
    (dest/path.name).write_text("collision")
    collision=subprocess.run([binary,"dir","set",dest],capture_output=True)
    assert collision.returncode and old.exists() and path.exists() and not (dest/"lists.jsonl").exists()
    (dest/path.name).unlink()
    (folder/"other.txt").write_text("keep")
    cli("dir","set",dest)
    assert (dest/path.name).exists() and not path.exists() and (folder/"other.txt").exists()
    assert (dest/"lists.jsonl").read_bytes() == lists.read_bytes()
    print("Passed directory collision and migration")

with tempfile.TemporaryDirectory() as tmp:
    test(Path(tmp))

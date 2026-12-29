import subprocess as sp
import tkinter as tk
from tkinter import filedialog, messagebox
from pathlib import Path
from tempfile import TemporaryDirectory


def render(clips, output):
    with TemporaryDirectory(dir=Path(output).parent) as folder:
        files = []
        for i, (source, start, end) in enumerate(clips):
            part = Path(folder) / f"{i}.mp4"
            sp.run(["ffmpeg", "-loglevel", "error", "-i", source, "-ss", str(start),
                    "-t", str(end-start), "-vf", "scale=1280:720,setsar=1",
                    "-r", "30", "-vcodec", "mpeg4", "-q:v", "3", "-an", part], check=True)
            files.append(f"file {part.name}")
        manifest = Path(folder) / "clips.txt"
        manifest.write_text("\n".join(files))
        result = Path(folder) / "out.mp4"
        sp.run(["ffmpeg", "-loglevel", "error", "-f", "concat", "-i", manifest.name,
                "-c", "copy", result], cwd=folder, check=True)
        result.replace(output)


def main():
    app = tk.Tk()
    app.title("OpenCuts")
    clips = []
    rows = tk.Listbox(app, width=60, height=12, bg="#132737", fg="white", font=("Segoe UI", 12))
    rows.pack()
    fields = []
    for label, value in [("시작(초)", "0"), ("종료(초)", "5")]:
        tk.Label(app, text=label).pack(side="left")
        field = tk.Entry(app, width=7)
        field.insert(0, value)
        field.pack(side="left")
        fields.append(field)

    def add():
        try:
            a, b = [float(f.get()) for f in fields]
            if not 0 <= a < b < float("inf"):
                raise ValueError
        except ValueError:
            return messagebox.showerror("시간 오류", "시작과 종료 시간을 확인하세요.")
        path = filedialog.askopenfilename()
        if path:
            clips.append((path, a, b))
            rows.insert("end", f"{a:g} – {b:g} s    {Path(path).name}")

    def remove():
        if rows.curselection():
            i = rows.curselection()[0]
            clips.pop(i)
            rows.delete(i)

    def export():
        if not clips:
            return
        path = filedialog.asksaveasfilename(defaultextension=".mp4")
        if path and Path(path).resolve() not in [Path(c[0]).resolve() for c in clips]:
            try:
                render(clips, path)
                messagebox.showinfo("저장 완료", path)
            except (OSError, sp.CalledProcessError) as error:
                messagebox.showerror("저장 실패", str(error))

    for label, action in [("구간 추가", add), ("삭제", remove), ("무음 MP4 저장", export)]:
        tk.Button(app, text=label, command=action).pack(side="left")
    app.mainloop()


if __name__ == "__main__":
    main()

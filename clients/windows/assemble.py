from pathlib import Path
import sys, shutil, zipfile, subprocess, os
base=Path(sys.base_prefix)
root=Path("Freefall")
py=root/"brain/python"
py.mkdir(parents=True,exist_ok=True)
for f in [*base.glob("*.dll"),base/"python.exe",base/"LICENSE.txt"]:
 shutil.copy(f,py)
shutil.copytree(base/"DLLs",py/"DLLs",dirs_exist_ok=True)
with zipfile.ZipFile(py/"python311.zip","w",zipfile.ZIP_DEFLATED) as z:
 for f in (base/"Lib").rglob("*.py"):
  rel=f.relative_to(base/"Lib")
  if rel.parts[0] not in ("site-packages","test","idlelib","tkinter","ensurepip"):
   z.write(f,str(rel))
(py/"python311._pth").write_text("python311.zip\nDLLs\nLib/site-packages\n../../agent\n")
shutil.copytree("brainlib",py/"Lib/site-packages",dirs_exist_ok=True)
(root/"bin").mkdir(exist_ok=True)
shutil.copy("../target/release/freefall-windows.exe",root/"bin")
shutil.copy("../target/release/nimbus-screen.exe",root/"bin")
net=Path(os.environ["WINDIR"])/"Microsoft.NET"
speech=next((net/"assembly/GAC_MSIL/System.Speech").rglob("System.Speech.dll"))
subprocess.run([str(net/"Framework64/v4.0.30319/csc.exe"),"/nologo","/target:exe",
                "/out:"+str(root/"bin/NimbusVoice.exe"),"/reference:"+str(speech),"NimbusVoice.cs"],check=True)
shutil.copytree("shell/src-tauri/agent",root/"agent",dirs_exist_ok=True)
for name in ("muse_agent.py","relay_agent.py","e2e.py","live_local.py"):
 shutil.copy("remote/"+name,root/"agent")
 shutil.copy("remote/"+name,"shell/src-tauri/agent")
shutil.copy("shell/src-tauri/target/release/freefall-windows-shell.exe",root/"Nimbus.exe")
shutil.copy("../../LICENSE",root/"LICENSE.txt")
with zipfile.ZipFile("Muse.pyz","w",zipfile.ZIP_DEFLATED) as z:
 z.write("remote/muse_console.py","__main__.py")
 z.write("remote/e2e.py","e2e.py")
 vendor=Path("remote/vendor")
 for f in vendor.rglob("*"):
  if f.is_file() and (f.suffix==".py" or "LICENSE" in f.name):
   z.write(f,str(f.relative_to(vendor)))

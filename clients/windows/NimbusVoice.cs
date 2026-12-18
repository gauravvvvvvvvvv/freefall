using System;
using System.Speech.Recognition;
using System.Text;
using System.Threading;

class NimbusVoice {
    static void Emit(string type, string text) {
        Console.WriteLine(type+" "+text.Replace("\n"," ").Replace("\r"," "));
    }
    static int Main(string[] args) {
        Console.OutputEncoding = new UTF8Encoding(false);
        try {
            var installed = SpeechRecognitionEngine.InstalledRecognizers();
            if (installed.Count == 0) throw new Exception("Install Windows speech recognition for your language.");
            var language = installed[0];
            foreach(var item in installed) if (item.Culture.Name=="en-US") language=item;
            using (var engine=new SpeechRecognitionEngine(language)) {
                var commands=new Choices("open browser","open my browser","fire up my browser",
                    "open YouTube","open Google","open calculator","open notepad","open settings",
                    "open file explorer","stop","stop listening","end session","cancel task");
                var grammar=new GrammarBuilder();
                grammar.Culture=language.Culture;
                grammar.Append(commands);
                engine.LoadGrammar(new Grammar(grammar));
                engine.LoadGrammar(new DictationGrammar());
                engine.EndSilenceTimeout=TimeSpan.FromMilliseconds(300);
                engine.EndSilenceTimeoutAmbiguous=TimeSpan.FromMilliseconds(530);
                if (args.Length==1 && args[0]=="--check") {
                    Console.WriteLine("Ready: "+language.Culture.Name);
                    return 0;
                }
                engine.AudioLevelUpdated += (sender,e) => Emit("level",e.AudioLevel.ToString());
                engine.SpeechHypothesized += (sender,e) => Emit("partial",e.Result.Text);
                engine.SpeechRecognized += (sender,e) => {
                    if(e.Result.Confidence>=0.55f) Emit("command",e.Result.Text);
                    else Emit("unclear", "Please repeat that");
                };
                engine.SpeechRecognitionRejected += (sender,e) => Emit("unclear","Please repeat that");
                using(var ended = new ManualResetEvent(false)){
                    engine.RecognizeCompleted += (sender,e) => ended.Set();
                    engine.SetInputToDefaultAudioDevice();
                    engine.RecognizeAsync(RecognizeMode.Multiple);
                    Emit("ready",language.Culture.Name);
                    ended.WaitOne();
                }
            }
        } catch(Exception ex) {Emit("error",ex.Message);return 1;}
        return 0;
    }
}

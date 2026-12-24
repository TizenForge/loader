using System;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Runtime.InteropServices;
using TizenForge;

// Runs on the PC. It maps the ARM loader and compares the memory with the file, but it does not run the loader.
static class LoaderTest
{
    static int failures;

    static void Check(string what, bool good)
    {
        Console.WriteLine((good ? "ok   " : "FAIL ") + what);
        failures += good ? 0 : 1;
    }

    static object Call(string name, params object[] args) =>
        typeof(Loader).GetMethod(name, BindingFlags.NonPublic | BindingFlags.Static).Invoke(null, args);

    static bool Refuses(byte[] data)
    {
        string path = Path.GetFullPath("refused-loader.so");
        File.WriteAllBytes(path, data);
        try { Call("Map", path, null); }
        catch (TargetInvocationException e) { return e.InnerException is BadImageFormatException; }
        return false;
    }

    static string Protection(long address)
    {
        foreach (string line in File.ReadLines("/proc/self/maps"))
        {
            string[] range = line.Split(' ')[0].Split('-');
            if (address >= Convert.ToInt64(range[0], 16) && address < Convert.ToInt64(range[1], 16))
                return line.Split(' ')[1].Substring(0, 3);
        }
        return "none";
    }

    static void Map(byte[] file)
    {
        string path = Path.GetFullPath("loader-under-test.so");
        File.WriteAllBytes(path, file);
        var args = new object[] { path, null };
        var bias = (IntPtr)Call("Map", args);
        int Word(int offset) => BitConverter.ToInt32(file, offset);
        Check("the entry is the ELF entry", (IntPtr)args[1] == bias + Word(24));
        int table = Word(28), count = BitConverter.ToUInt16(file, 44);
        var loads = Enumerable.Range(0, count).Select(i => table + i * 32).Where(ph => Word(ph) == 1).ToList();
        Check("the loader has more than one segment", loads.Count > 1);
        foreach (int ph in loads)
        {
            int offset = Word(ph + 4), address = Word(ph + 8), size = Word(ph + 16), total = Word(ph + 20), flags = Word(ph + 24);
            var memory = new byte[total];
            Marshal.Copy(bias + address, memory, 0, total);
            string wanted = ((flags & 4) != 0 ? "r" : "-") + ((flags & 2) != 0 ? "w" : "-") + ((flags & 1) != 0 ? "x" : "-");
            Check($"segment 0x{address:x} has the bytes of the file", memory.Take(size).SequenceEqual(file.Skip(offset).Take(size)));
            Check($"segment 0x{address:x} has zeros after them", memory.Skip(size).All(b => b == 0));
            Check($"segment 0x{address:x} is {wanted}", Protection((long)bias + address) == wanted && Protection((long)bias + address + total - 1) == wanted);
        }
    }

    static void Copy(byte[] file)
    {
        var args = new object[] { Path.GetFullPath("loader-under-test.so"), null };
        var bias = (IntPtr)Call("Map", args);
        Call("CopyAndProtect", bias, 4096, 5);
        var memory = new byte[4096];
        Marshal.Copy(bias, memory, 0, memory.Length);
        Check("a copied page has the bytes of the file", memory.SequenceEqual(file.Take(memory.Length)));
        Check("a copied page has its protection", Protection((long)bias) == "r-x");
    }

    static void Trace()
    {
        string request = Path.GetFullPath("trace.request"), token = new string('a', 32);
        File.WriteAllText(request, token + "\nlibc.so.6 getuid\n");
        CallProgram("StartTrace", new object[] { request });
        Loader.Step("error.a/b: c");
        Check("the trace writes the first step", File.Exists(Path.GetFullPath("trace." + token + ".step.dotnet")));
        Check("the trace writes a safe name", File.Exists(Path.GetFullPath("trace." + token + ".step.error.a_b_c")));
        Loader.Step = null;
        File.WriteAllText(request, "../" + token.Substring(3) + "\n");
        CallProgram("StartTrace", new object[] { request });
        Check("the trace refuses another token", Loader.Step == null);
    }

    static object CallProgram(string name, object[] args) =>
        typeof(Loader).Assembly.GetType("Program").GetMethod(name, BindingFlags.NonPublic | BindingFlags.Static).Invoke(null, args);

    static void Marker()
    {
        string folder = Path.GetFullPath("marker");
        Directory.CreateDirectory(folder);
        string status = Path.Combine(folder, "status");
        string smack = Path.Combine(folder, "current");
        File.WriteAllText(status, "Uid:\t0\t0\t0\t0\nGid:\t0\t0\t0\t0\nGroups:\t0 29 44 \nCapInh:\t00000000002000e2\nCapPrm:\t0000003fffffffff\nCapEff:\t0000003fffffffff\nCapBnd:\t0000003fffffffff\nCapAmb:\t0000000000000000\nNoNewPrivs:\t0\n");
        File.WriteAllText(smack, "User\n");
        string expected = "uid=0;gid=0;groups=0,29,44;inh=0x2000e2;prm=0x3fffffffff;eff=0x3fffffffff;bnd=0x3fffffffff;amb=0x0;nnp=0;smack=User";
        var match = new object[] { expected, status, smack, null };
        Check("the switch marker accepts the matching identity", (bool)CallProgram("IdentityMatches", match));
        var wrong = new object[] { expected.Replace("uid=0", "uid=901"), status, smack, null };
        Check("the switch marker rejects another uid", !(bool)CallProgram("IdentityMatches", wrong));
        var label = new object[] { expected.Replace("smack=User", "smack=System"), status, smack, null };
        Check("the switch marker rejects another Smack label", !(bool)CallProgram("IdentityMatches", label));

        var empty = new object[] { "" };
        Check("the switch arguments decode empty", ((string[])CallProgram("DecodeArguments", empty)).Length == 0);
        var broken = new object[] { "not base64" };
        Check("the switch arguments reject invalid base64", CallProgram("DecodeArguments", broken) == null);
        var badLength = new object[] { Convert.ToBase64String(new byte[] { 5, 0, 0, 0, 65 }) };
        Check("the switch arguments reject a short length", CallProgram("DecodeArguments", badLength) == null);

        Environment.SetEnvironmentVariable("TIZENFORGE_LOADER_CONFIRM_FD", "");
        var absent = new object[] { folder, null };
        Check("a missing confirmation descriptor is allowed", (bool)CallProgram("ConfirmApplied", absent));
        Environment.SetEnvironmentVariable("TIZENFORGE_LOADER_CONFIRM_FD", "2");
        var invalid = new object[] { folder, null };
        Check("a low confirmation descriptor is refused", !(bool)CallProgram("ConfirmApplied", invalid));
        Environment.SetEnvironmentVariable("TIZENFORGE_LOADER_CONFIRM_FD", "");
        foreach (string name in new[]
        {
            "TIZENFORGE_LOADER_APPLIED", "TIZENFORGE_LOADER_ARGS", "TIZENFORGE_LOADER_LIBRARY",
            "TIZENFORGE_LOADER_BASE_DIR", "TIZENFORGE_LOADER_DATA_DIR", "TIZENFORGE_LOADER_CONFIRM_FD",
            "TIZENFORGE_LOADER_OWNER_PID", "TIZENFORGE_LOADER_APP_LIBRARY", "TIZENFORGE_LOADER_CONTEXT",
        })
            Environment.SetEnvironmentVariable(name, "value");
        CallProgram("ClearSwitchVariables", new object[0]);
        Check(
            "the switch clears all TIZENFORGE_LOADER variables",
            new[]
            {
                "TIZENFORGE_LOADER_APPLIED", "TIZENFORGE_LOADER_ARGS", "TIZENFORGE_LOADER_LIBRARY",
                "TIZENFORGE_LOADER_BASE_DIR", "TIZENFORGE_LOADER_DATA_DIR", "TIZENFORGE_LOADER_CONFIRM_FD",
                "TIZENFORGE_LOADER_OWNER_PID", "TIZENFORGE_LOADER_APP_LIBRARY", "TIZENFORGE_LOADER_CONTEXT",
            }.All(name => Environment.GetEnvironmentVariable(name) == null)
        );
        Check("the current process is alive", (bool)CallProgram("ProcessAlive", new object[] { Environment.ProcessId }));
        Check("a missing process is not alive", !(bool)CallProgram("ProcessAlive", new object[] { 2147483647 }));
    }

    static int Main(string[] args)
    {
        byte[] file = File.ReadAllBytes(args[0]);
        Map(file);
        Copy(file);
        Trace();
        Check("the loader has the same interface version", Loader.Start == int.Parse(args[1]));
        Check("a short file is refused", Refuses(new byte[20]));
        byte[] other = (byte[])file.Clone();
        other[18] = 62;
        Check("a file for another processor is refused", Refuses(other));

        string folder = Path.GetFullPath("org.example.test"), link = Path.GetFullPath("link");
        Directory.CreateDirectory(Path.Combine(folder, "bin"));
        File.CreateSymbolicLink(link, folder);
        foreach (string root in new[] { folder, link })
        {
            AppDomain.CurrentDomain.SetData("APP_CONTEXT_BASE_DIRECTORY", root + "/bin/");
            Check("the package folder of " + Path.GetFileName(root), (string)Call("PackageRoot") == folder);
            Check("the data folder of " + Path.GetFileName(root), Loader.DataDirectory("sub") == "/home/owner/apps_rw/org.example.test/data/sub");
        }
        string runtime = Path.GetFullPath("org.example.runtime/shared/res");
        Directory.CreateDirectory(runtime);
        string fallback = Path.Combine(folder, "bin");
        Check("a library without a loader next to it uses the loader of the app", (string)Call("LoaderDirectory", Path.Combine(runtime, "libhost.so"), fallback) == fallback);
        File.WriteAllBytes(Path.Combine(runtime, "libtfloader.so"), file);
        Check("a library with a loader next to it uses that loader", (string)Call("LoaderDirectory", Path.Combine(runtime, "libhost.so"), fallback) == runtime);
        Check("a library name uses the loader of the app", (string)Call("LoaderDirectory", "libhost.so", fallback) == fallback);
        var native = (string[])Call("NativeArguments", new object[] { new[] { "one", "two" } });
        Check("the native arguments end with null", native.Length == 4 && native[0] != null && native[1] == "one" && native[2] == "two" && native[3] == null);
        Marker();
        Check("the staged run API", typeof(Loader).GetMethod("RunStaged", new[] { typeof(string), typeof(string) }) != null);
        Check(
            "the explicit run API",
            typeof(Loader).GetMethod("RunFrom", new[] { typeof(string), typeof(string), typeof(string), typeof(string[]) }) != null
        );
        Console.WriteLine(failures + " failures");
        return failures == 0 ? 0 : 1;
    }
}

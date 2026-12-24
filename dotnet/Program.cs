using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Xml.Linq;

/// <summary>TizenForge Loader entry for Tizen apps and command-line runs.</summary>
static class Program
{
    const string Usage =
        "usage: TizenForge.Loader [--library LIBRARY | --appid APPID] [--base-dir DIR] [--data-dir DIR] [--context CONTEXT] [-- ARGS...]\n" +
        "       TizenForge.Loader (started by Tizen, reads AUL_APPID)";
    const string LibraryKey = "tizenforge.loader.library";
    const string ContextKey = "tizenforge.loader.context";
    const string TraceKey = "tizenforge.loader.trace";
    const string AppLibraryVariable = "TIZENFORGE_LOADER_APP_LIBRARY";
    const string ContextVariable = "TIZENFORGE_LOADER_CONTEXT";
    const string AppliedVariable = "TIZENFORGE_LOADER_APPLIED";
    const string ArgumentsVariable = "TIZENFORGE_LOADER_ARGS";
    const string LibraryVariable = "TIZENFORGE_LOADER_LIBRARY";
    const string BaseVariable = "TIZENFORGE_LOADER_BASE_DIR";
    const string DataVariable = "TIZENFORGE_LOADER_DATA_DIR";
    const string ConfirmVariable = "TIZENFORGE_LOADER_CONFIRM_FD";
    const string OwnerVariable = "TIZENFORGE_LOADER_OWNER_PID";
    const string LogFile = "tizenforge-loader.log";
    const int Esrch = 3;
    const int Eintr = 4;
    const int PidfdOpen = 434;
    const short PollIn = 1;
    const int Sigterm = 15;
    // The app library gives its main function 5 s.
    const int EndTimeout = 6000;
    const string RootLibrary = "libtfroot.so";

    static int Main(string[] args)
    {
        if (IsCommand(args))
            return RunCommand(args);
        return RunTizenApp();
    }

    static bool IsCommand(string[] args)
    {
        if (args.Length == 0)
            return false;
        string first = args[0];
        return first == "--library" || first == "--appid" || first == "--base-dir" || first == "--data-dir"
            || first == "--context" || first == "--help" || first == "-h" || first == "--";
    }

    static int RunTizenApp()
    {
        string applied = Environment.GetEnvironmentVariable(AppliedVariable);
        if (!string.IsNullOrEmpty(applied))
            return RunApplied(applied);
        string appId = Environment.GetEnvironmentVariable("AUL_APPID");
        if (string.IsNullOrEmpty(appId))
            return Error("no command arguments and AUL_APPID is not set");
        string root = Environment.GetEnvironmentVariable("AUL_ROOT_PATH");
        string manifest = FindManifest(
            root,
            Path.GetFullPath(Path.Combine(AppContext.BaseDirectory, "..")));
        if (manifest == null)
            return Error("tizen-manifest.xml is missing");
        string library = LookupMetadata(manifest, appId, LibraryKey);
        if (library == null)
            return Error("the manifest has no library for app " + appId);
        StartTrace(LookupMetadata(manifest, appId, TraceKey));
        string context = LookupMetadata(manifest, appId, ContextKey);
        if (string.IsNullOrEmpty(context) || context == "owner")
            return TizenForge.Loader.Run(library);
        return RunEscalation(library, context, null, null, null);
    }

    // A PC without root cannot read host.log, but it can list the names in the SDK staging folder. The request file has
    // the token of the check in its first line, and each step becomes an empty file <request without suffix>.<token>.step.<step>.
    static void StartTrace(string request)
    {
        if (string.IsNullOrEmpty(request))
            return;
        try
        {
            string token;
            using (var reader = new StreamReader(request))
                token = (reader.ReadLine() ?? "").Trim();
            if (token.Length != 32)
                return;
            foreach (char c in token)
                if (!(c >= '0' && c <= '9' || c >= 'a' && c <= 'f'))
                    return;
            string prefix = Path.ChangeExtension(request, null) + "." + token + ".step.";
            TizenForge.Loader.Step = step =>
            {
                try { File.WriteAllText(prefix + StepName(step), ""); } catch { }
            };
            TizenForge.Loader.Step("dotnet");
        }
        catch
        {
        }
    }

    static string StepName(string step)
    {
        var name = new StringBuilder();
        foreach (char c in step)
        {
            if (name.Length == 120)
                break;
            bool safe = c >= '0' && c <= '9' || c >= 'a' && c <= 'z' || c >= 'A' && c <= 'Z' || c == '.' || c == '-';
            if (safe || name.Length == 0 || name[name.Length - 1] != '_')
                name.Append(safe ? c : '_');
        }
        return name.ToString();
    }

    [DllImport("libc.so.6", SetLastError = true)]
    static extern int setenv([MarshalAs(UnmanagedType.LPStr)] string name, [MarshalAs(UnmanagedType.LPStr)] string value, int overwrite);

    [DllImport("libc.so.6", SetLastError = true)]
    static extern IntPtr write(int fd, byte[] buffer, UIntPtr count);

    [DllImport("libc.so.6")]
    static extern int close(int fd);

    [DllImport("libc.so.6", SetLastError = true)]
    static extern int kill(int pid, int signal);

    [StructLayout(LayoutKind.Sequential)]
    struct PollFd
    {
        public int Fd;
        public short Events;
        public short Revents;
    }

    [DllImport("libc.so.6", SetLastError = true)]
    static extern int syscall(int number, int pid, uint flags);

    [DllImport("libc.so.6", SetLastError = true)]
    static extern int poll(ref PollFd data, UIntPtr count, int timeout);

    [DllImport("libc.so.6")]
    static extern int getpid();

    [DllImport("libc.so.6")]
    static extern void _exit(int status);

    static void SetNativeVariable(string name, string value)
    {
        Environment.SetEnvironmentVariable(name, value);
        setenv(name, value, 1);
    }

    static void ClearSwitchVariables()
    {
        foreach (string name in new[]
        {
            AppliedVariable, ArgumentsVariable, LibraryVariable, BaseVariable, DataVariable, ConfirmVariable,
            OwnerVariable, AppLibraryVariable, ContextVariable,
        })
            Environment.SetEnvironmentVariable(name, null);
    }

    static int RunEscalation(string library, string context, string baseDir, string dataDir, string[] arguments)
    {
        SetNativeVariable(AppLibraryVariable, library);
        SetNativeVariable(ContextVariable, context);
        if (baseDir == null)
            return TizenForge.Loader.Run(RootLibrary);
        string basePath = Path.GetFullPath(baseDir);
        string dataPath = string.IsNullOrEmpty(dataDir) ? basePath : Path.GetFullPath(dataDir);
        return TizenForge.Loader.RunFrom(RootLibrary, basePath, dataPath, arguments ?? new string[0]);
    }

    static int RunApplied(string expectedText)
    {
        string library = Environment.GetEnvironmentVariable(LibraryVariable);
        string baseDir = Environment.GetEnvironmentVariable(BaseVariable);
        string dataDir = Environment.GetEnvironmentVariable(DataVariable);
        string encoded = Environment.GetEnvironmentVariable(ArgumentsVariable) ?? "";
        if (string.IsNullOrEmpty(library) || string.IsNullOrEmpty(baseDir) || string.IsNullOrEmpty(dataDir))
            return AppliedError(dataDir, "the switch marker is incomplete");
        string[] arguments = DecodeArguments(encoded);
        if (arguments == null)
            return AppliedError(dataDir, "the switch arguments are invalid");
        string ownerText = Environment.GetEnvironmentVariable(OwnerVariable);
        int ownerPid;
        if (string.IsNullOrEmpty(ownerText)
            || !int.TryParse(ownerText, NumberStyles.None, CultureInfo.InvariantCulture, out ownerPid)
            || ownerPid <= 0)
            return AppliedError(dataDir, "the switch marker has no valid owner process id");
        string reason;
        if (!IdentityMatches(expectedText, "/proc/self/status", "/proc/self/attr/current", out reason))
            return AppliedError(dataDir, "the process identity is invalid: " + reason);
        if (!ConfirmApplied(dataDir, out string confirmReason))
            return AppliedError(dataDir, confirmReason);
        ClearSwitchVariables();
        StartOwnerWatchdog(ownerPid);
        return TizenForge.Loader.RunFrom(library, baseDir, dataDir, arguments);
    }

    static void StartOwnerWatchdog(int ownerPid)
    {
        var thread = new Thread(() =>
        {
            // A kernel before 5.3 has no pidfd, and the owner can end before this thread starts.
            if (!WaitForEnd(ownerPid))
                while (ProcessAlive(ownerPid))
                    Thread.Sleep(250);
            // The app can give the TV its usual state back. Without a handler of the app, .NET ends the process.
            kill(getpid(), Sigterm);
            Thread.Sleep(EndTimeout);
            _exit(0);
        });
        thread.IsBackground = true;
        thread.Start();
    }

    static bool WaitForEnd(int pid)
    {
        int fd = syscall(PidfdOpen, pid, 0);
        if (fd < 0)
            return false;
        var data = new PollFd { Fd = fd, Events = PollIn };
        int count;
        do
            count = poll(ref data, (UIntPtr)1, -1);
        while (count < 0 && Marshal.GetLastWin32Error() == Eintr);
        close(fd);
        return count > 0;
    }

    static bool ProcessAlive(int pid)
    {
        if (kill(pid, 0) != 0 && Marshal.GetLastWin32Error() == Esrch)
            return false;
        try
        {
            string stat = File.ReadAllText("/proc/" + pid.ToString(CultureInfo.InvariantCulture) + "/stat");
            int end = stat.LastIndexOf(')');
            if (end >= 0 && end + 2 < stat.Length && (stat[end + 2] == 'Z' || stat[end + 2] == 'X'))
                return false;
        }
        catch
        {
        }
        return true;
    }

    static bool ConfirmApplied(string dataDir, out string reason)
    {
        string text = Environment.GetEnvironmentVariable(ConfirmVariable);
        if (string.IsNullOrEmpty(text))
        {
            reason = "";
            return true;
        }
        int fd;
        if (!int.TryParse(text, NumberStyles.None, CultureInfo.InvariantCulture, out fd) || fd < 3)
        {
            reason = "the confirmation descriptor is invalid";
            return false;
        }
        byte[] data = new byte[] { 1 };
        IntPtr count = write(fd, data, (UIntPtr)1);
        int error = Marshal.GetLastWin32Error();
        close(fd);
        if (count != (IntPtr)1)
        {
            reason = "cannot write the confirmation: " + new System.ComponentModel.Win32Exception(error).Message;
            return false;
        }
        reason = "";
        return true;
    }

    static int RunCommand(string[] args)
    {
        string library = null;
        string appId = null;
        string baseDir = AppContext.BaseDirectory;
        string dataDir = null;
        string context = null;
        var forwarded = new List<string>();
        for (int i = 0; i < args.Length; i++)
        {
            string arg = args[i];
            if (arg == "--")
            {
                for (i++; i < args.Length; i++)
                    forwarded.Add(args[i]);
                break;
            }
            if (arg == "--help" || arg == "-h")
            {
                Console.WriteLine(Usage);
                return 0;
            }
            if (arg == "--library" || arg == "--appid" || arg == "--base-dir" || arg == "--data-dir" || arg == "--context")
            {
                if (i + 1 >= args.Length)
                    return Error(arg + " needs a value");
                string value = args[++i];
                if (arg == "--library")
                    library = value;
                else if (arg == "--appid")
                    appId = value;
                else if (arg == "--base-dir")
                    baseDir = value;
                else if (arg == "--data-dir")
                    dataDir = value;
                else
                    context = value;
                continue;
            }
            return Error("unknown argument: " + arg);
        }
        if (string.IsNullOrEmpty(library) == string.IsNullOrEmpty(appId))
            return Error("give one of --library and --appid");
        string basePath = Path.GetFullPath(baseDir);
        if (string.IsNullOrEmpty(dataDir))
            dataDir = basePath;
        if (appId != null)
        {
            string manifest = FindManifest(basePath);
            if (manifest == null)
                return Error("tizen-manifest.xml is missing in " + basePath);
            library = LookupMetadata(manifest, appId, LibraryKey);
            if (library == null)
                return Error("the manifest has no library for app " + appId);
            if (context == null)
                context = LookupMetadata(manifest, appId, ContextKey);
        }
        if (string.IsNullOrEmpty(context) || context == "owner")
            return TizenForge.Loader.RunFrom(library, basePath, Path.GetFullPath(dataDir), forwarded.ToArray());
        return RunEscalation(library, context, basePath, Path.GetFullPath(dataDir), forwarded.ToArray());
    }

    static string FindManifest(params string[] roots)
    {
        foreach (string root in roots)
        {
            if (string.IsNullOrEmpty(root))
                continue;
            string path = Path.Combine(root, "tizen-manifest.xml");
            if (File.Exists(path))
                return path;
        }
        return null;
    }

    static string LookupMetadata(string manifest, string appId, string key)
    {
        XDocument document = XDocument.Load(manifest);
        XElement root = document.Root;
        if (root == null)
            return null;
        foreach (XElement app in root.Elements())
        {
            if ((string)app.Attribute("appid") != appId)
                continue;
            foreach (XElement element in app.Elements())
            {
                if (element.Name.LocalName == "metadata"
                    && (string)element.Attribute("key") == key)
                    return (string)element.Attribute("value");
            }
        }
        return null;
    }

    static string[] DecodeArguments(string encoded)
    {
        if (encoded.Length == 0)
            return new string[0];
        byte[] data;
        try
        {
            data = Convert.FromBase64String(encoded);
        }
        catch (FormatException)
        {
            return null;
        }
        var arguments = new List<string>();
        int offset = 0;
        while (offset < data.Length)
        {
            if (offset + 4 > data.Length)
                return null;
            uint length = (uint)(data[offset] | data[offset + 1] << 8 | data[offset + 2] << 16 | data[offset + 3] << 24);
            offset += 4;
            if (length > (uint)(data.Length - offset))
                return null;
            arguments.Add(Encoding.UTF8.GetString(data, offset, (int)length));
            offset += (int)length;
        }
        return arguments.ToArray();
    }

    static bool IdentityMatches(string expectedText, string statusPath, string smackPath, out string reason)
    {
        var expected = new Dictionary<string, string>();
        foreach (string part in expectedText.Split(';'))
        {
            int equals = part.IndexOf('=');
            if (equals <= 0)
            {
                reason = "the expected identity is invalid";
                return false;
            }
            expected[part.Substring(0, equals)] = part.Substring(equals + 1);
        }
        string uidText, gidText, groupsText, inhText, prmText, effText, bndText, ambText, nnpText, smackText;
        if (!expected.TryGetValue("uid", out uidText)
            || !expected.TryGetValue("gid", out gidText)
            || !expected.TryGetValue("groups", out groupsText)
            || !expected.TryGetValue("inh", out inhText)
            || !expected.TryGetValue("prm", out prmText)
            || !expected.TryGetValue("eff", out effText)
            || !expected.TryGetValue("bnd", out bndText)
            || !expected.TryGetValue("amb", out ambText)
            || !expected.TryGetValue("nnp", out nnpText)
            || !expected.TryGetValue("smack", out smackText))
        {
            reason = "the expected identity is incomplete";
            return false;
        }
        uint uid, gid;
        ulong inh, prm, eff, bnd, amb;
        byte nnp;
        if (!uint.TryParse(uidText, NumberStyles.None, CultureInfo.InvariantCulture, out uid)
            || !uint.TryParse(gidText, NumberStyles.None, CultureInfo.InvariantCulture, out gid)
            || !TryParseCapability(inhText, out inh)
            || !TryParseCapability(prmText, out prm)
            || !TryParseCapability(effText, out eff)
            || !TryParseCapability(bndText, out bnd)
            || !TryParseCapability(ambText, out amb)
            || !byte.TryParse(nnpText, NumberStyles.None, CultureInfo.InvariantCulture, out nnp))
        {
            reason = "the expected identity has invalid numbers";
            return false;
        }
        var expectedGroups = new List<uint>();
        foreach (string item in groupsText.Split(new[] { ',' }, StringSplitOptions.RemoveEmptyEntries))
        {
            uint group;
            if (!uint.TryParse(item, NumberStyles.None, CultureInfo.InvariantCulture, out group))
            {
                reason = "the expected groups are invalid";
                return false;
            }
            expectedGroups.Add(group);
        }
        expectedGroups.Sort();
        bool haveUid = false, haveGid = false, haveGroups = false, haveInh = false, havePrm = false;
        bool haveEff = false, haveBnd = false, haveAmb = false, haveNnp = false;
        uint actualUid = 0, actualGid = 0;
        byte actualNnp = 0;
        ulong actualInh = 0, actualPrm = 0, actualEff = 0, actualBnd = 0, actualAmb = 0;
        var actualGroups = new List<uint>();
        string[] lines;
        try
        {
            lines = File.ReadAllLines(statusPath);
        }
        catch (Exception e)
        {
            reason = "cannot read the process status: " + e.Message;
            return false;
        }
        foreach (string line in lines)
        {
            int colon = line.IndexOf(':');
            if (colon <= 0)
                continue;
            string key = line.Substring(0, colon);
            string value = line.Substring(colon + 1).Trim();
            if (key == "Uid" || key == "Gid")
            {
                string[] fields = value.Split(new[] { ' ', '\t' }, StringSplitOptions.RemoveEmptyEntries);
                if (fields.Length != 4)
                {
                    reason = "the " + key + " fields are invalid";
                    return false;
                }
                uint[] numbers = new uint[4];
                for (int index = 0; index < 4; index++)
                {
                    if (!uint.TryParse(fields[index], NumberStyles.None, CultureInfo.InvariantCulture, out numbers[index])
                        || numbers[index] != numbers[0])
                    {
                        reason = "the " + key + " fields differ";
                        return false;
                    }
                }
                if (key == "Uid")
                {
                    actualUid = numbers[0];
                    haveUid = true;
                }
                else
                {
                    actualGid = numbers[0];
                    haveGid = true;
                }
                continue;
            }
            if (key == "Groups")
            {
                actualGroups.Clear();
                foreach (string item in value.Split(new[] { ' ', '\t' }, StringSplitOptions.RemoveEmptyEntries))
                {
                    uint group;
                    if (!uint.TryParse(item, NumberStyles.None, CultureInfo.InvariantCulture, out group))
                    {
                        reason = "the process groups are invalid";
                        return false;
                    }
                    actualGroups.Add(group);
                }
                actualGroups.Sort();
                haveGroups = true;
                continue;
            }
            if (key == "NoNewPrivs")
            {
                if (!byte.TryParse(value, NumberStyles.None, CultureInfo.InvariantCulture, out actualNnp))
                {
                    reason = "the NoNewPrivs field is invalid";
                    return false;
                }
                haveNnp = true;
                continue;
            }
            ulong capability;
            if (key == "CapInh" || key == "CapPrm" || key == "CapEff" || key == "CapBnd" || key == "CapAmb")
            {
                if (!ulong.TryParse(value, NumberStyles.AllowHexSpecifier, CultureInfo.InvariantCulture, out capability))
                {
                    reason = "the " + key + " field is invalid";
                    return false;
                }
                if (key == "CapInh")
                {
                    actualInh = capability;
                    haveInh = true;
                }
                else if (key == "CapPrm")
                {
                    actualPrm = capability;
                    havePrm = true;
                }
                else if (key == "CapEff")
                {
                    actualEff = capability;
                    haveEff = true;
                }
                else if (key == "CapBnd")
                {
                    actualBnd = capability;
                    haveBnd = true;
                }
                else
                {
                    actualAmb = capability;
                    haveAmb = true;
                }
            }
        }
        if (!haveUid || !haveGid || !haveGroups || !haveInh || !havePrm || !haveEff || !haveBnd || !haveAmb || !haveNnp)
        {
            reason = "the process status is incomplete";
            return false;
        }
        if (actualUid != uid)
        {
            reason = "uid " + actualUid.ToString(CultureInfo.InvariantCulture) + " is not " + uid.ToString(CultureInfo.InvariantCulture);
            return false;
        }
        if (actualGid != gid)
        {
            reason = "gid " + actualGid.ToString(CultureInfo.InvariantCulture) + " is not " + gid.ToString(CultureInfo.InvariantCulture);
            return false;
        }
        if (actualGroups.Count != expectedGroups.Count)
        {
            reason = "the groups differ";
            return false;
        }
        for (int index = 0; index < expectedGroups.Count; index++)
        {
            if (actualGroups[index] != expectedGroups[index])
            {
                reason = "the groups differ";
                return false;
            }
        }
        if (actualInh != inh || actualPrm != prm || actualEff != eff || actualBnd != bnd || actualAmb != amb)
        {
            reason = "the capability sets differ: inh=0x" + actualInh.ToString("x", CultureInfo.InvariantCulture)
                + " prm=0x" + actualPrm.ToString("x", CultureInfo.InvariantCulture)
                + " eff=0x" + actualEff.ToString("x", CultureInfo.InvariantCulture)
                + " bnd=0x" + actualBnd.ToString("x", CultureInfo.InvariantCulture)
                + " amb=0x" + actualAmb.ToString("x", CultureInfo.InvariantCulture);
            return false;
        }
        if (actualNnp != nnp)
        {
            reason = "NoNewPrivs " + actualNnp.ToString(CultureInfo.InvariantCulture) + " is not " + nnp.ToString(CultureInfo.InvariantCulture);
            return false;
        }
        string smack;
        try
        {
            smack = File.ReadAllText(smackPath).Trim('\0', '\n', '\r', ' ', '\t');
        }
        catch (Exception e)
        {
            reason = "cannot read the Smack label: " + e.Message;
            return false;
        }
        if (smack != smackText)
        {
            reason = "the Smack label is " + smack + " not " + smackText;
            return false;
        }
        reason = "";
        return true;
    }

    static bool TryParseCapability(string text, out ulong capability)
    {
        if (text.StartsWith("0x", StringComparison.OrdinalIgnoreCase))
            return ulong.TryParse(text.Substring(2), NumberStyles.AllowHexSpecifier, CultureInfo.InvariantCulture, out capability);
        return ulong.TryParse(text, NumberStyles.None, CultureInfo.InvariantCulture, out capability);
    }

    static int AppliedError(string dataDir, string message)
    {
        string text = "tizenforge loader: " + message;
        Console.Error.WriteLine(text);
        try
        {
            string directory = string.IsNullOrEmpty(dataDir) ? "/tmp" : dataDir;
            Directory.CreateDirectory(directory);
            File.AppendAllText(Path.Combine(directory, LogFile), text + "\n");
        }
        catch
        {
        }
        return 2;
    }

    static int Error(string message)
    {
        Console.Error.WriteLine("tizenforge loader: " + message);
        Console.Error.WriteLine(Usage);
        return 2;
    }
}

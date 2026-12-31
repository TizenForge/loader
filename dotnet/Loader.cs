using System;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;

namespace TizenForge
{
    /// <summary>Starts a packaged native app library through the loader.</summary>
    public static class Loader
    {
        /// <summary>Version of the arguments of tizenforge_start that this host gives to the loader.</summary>
        public const int Start = 1;

        const string LoaderFile = "libtfloader.so";
        const int Page = 4096;
        const uint PtLoad = 1;
        const int ProtRead = 1, ProtWrite = 2, ProtExec = 4;
        const int MapPrivate = 0x02, MapAnonymous = 0x20, MapFixed = 0x10;
        const int ORdonly = 0;
        const int RtldLazy = 1;
        const int ArmCacheFlush = 0x0f0002;

        [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
        delegate int StartFn(int abi, IntPtr bias, IntPtr dlsym, int argc,
            [MarshalAs(UnmanagedType.LPArray, ArraySubType = UnmanagedType.LPStr)] string[] argv,
            [MarshalAs(UnmanagedType.LPStr)] string root,
            [MarshalAs(UnmanagedType.LPStr)] string dataDir,
            [MarshalAs(UnmanagedType.LPStr)] string library);

        [DllImport("libc.so.6", SetLastError = true)] static extern IntPtr mmap(IntPtr address, UIntPtr length, int prot, int flags, int fd, IntPtr offset);
        [DllImport("libc.so.6", SetLastError = true)] static extern int mprotect(IntPtr address, UIntPtr length, int prot);
        [DllImport("libc.so.6", SetLastError = true)] static extern int open([MarshalAs(UnmanagedType.LPStr)] string path, int flags);
        [DllImport("libc.so.6")] static extern int close(int fd);
        [DllImport("libc.so.6")] static extern int syscall(int number, IntPtr begin, IntPtr end, int flags);
        [DllImport("libc.so.6")] static extern void _exit(int status);
        [DllImport("libc.so.6")] static extern IntPtr readlink([MarshalAs(UnmanagedType.LPStr)] string path, byte[] target, UIntPtr size);
        [DllImport("libdl.so.2")] static extern IntPtr dlopen([MarshalAs(UnmanagedType.LPStr)] string library, int flags);
        [DllImport("libdl.so.2", EntryPoint = "dlsym")] static extern IntPtr Symbol(IntPtr library, [MarshalAs(UnmanagedType.LPStr)] string name);

        /// <summary>Gets the name of each start step that completes, for a check that must find where a start stops.</summary>
        public static Action<string> Step;

        // The call that the TV refused for the file mapping, or null if the code is a mapping of the file.
        static string copyReason;

        /// <summary>Starts the library of the installed package with the process arguments.</summary>
        public static int Run(string library) => Run(library, "");

        /// <summary>Starts the library of the installed package with a subfolder of the app data folder.</summary>
        public static int Run(string library, string dataSub) =>
            RunWithArguments(library, PackageRoot(), DataDirectory(dataSub), LoaderBinDirectory(), CommandArguments());

        /// <summary>Starts a library in a staging folder that the TV did not install. The loader reads res/app and writes host.log in the root folder.</summary>
        public static int RunStaged(string library, string root) => RunStaged(library, root, CommandArguments());

        /// <summary>Starts a library in a staging folder with the given arguments. The loader reads res/app and writes host.log in the root folder.</summary>
        public static int RunStaged(string library, string root, string[] arguments)
        {
            string path = CleanPath(root);
            return RunWithArguments(library, path, path, AppContext.BaseDirectory, arguments);
        }

        /// <summary>Starts a library from a base directory that holds res/app, and libtfloader.so in bin or the base directory, and writes host.log in the data directory.</summary>
        public static int RunFrom(string library, string baseDirectory, string dataDirectory, string[] arguments)
        {
            string basePath = CleanPath(baseDirectory);
            string bin = Path.Combine(basePath, "bin");
            string loaderDir = File.Exists(Path.Combine(bin, LoaderFile)) ? bin : basePath;
            return RunWithArguments(library, basePath, CleanPath(dataDirectory), loaderDir, arguments);
        }

        static string CleanPath(string path)
        {
            string full = Path.GetFullPath(path);
            while (full.Length > 1 && full.EndsWith(Path.DirectorySeparatorChar.ToString()))
                full = full.Substring(0, full.Length - 1);
            return full;
        }

        static string[] CommandArguments()
        {
            string[] processArgs = Environment.GetCommandLineArgs();
            var arguments = new string[Math.Max(0, processArgs.Length - 1)];
            if (processArgs.Length > 1)
                Array.Copy(processArgs, 1, arguments, 0, arguments.Length);
            return arguments;
        }

        // C code expects a null pointer after the last argument.
        static string[] NativeArguments(string[] arguments)
        {
            string[] processArgs = Environment.GetCommandLineArgs();
            var argv = new string[arguments.Length + 2];
            argv[0] = processArgs.Length > 0 ? processArgs[0] : "";
            Array.Copy(arguments, 0, argv, 1, arguments.Length);
            return argv;
        }

        static int RunWithArguments(string library, string root, string dataDir, string loaderDir, string[] arguments)
        {
            int code;
            try
            {
                Directory.CreateDirectory(dataDir);
                if (Path.IsPathRooted(library) && !File.Exists(library))
                {
                    File.AppendAllText(Path.Combine(dataDir, "host.log"), "host: " + library + " is missing\n");
                    _exit(1);
                }
                string[] argv = NativeArguments(arguments ?? new string[0]);
                IntPtr dlsym = Symbol(dlopen("libdl.so.2", RtldLazy), "dlsym");
                IntPtr bias = Map(Path.Combine(LoaderDirectory(library, loaderDir), LoaderFile), out IntPtr entry);
                Step?.Invoke(copyReason == null ? "mapped.file" : "mapped.copy." + copyReason);
                code = Marshal.GetDelegateForFunctionPointer<StartFn>(entry)(Start, bias, dlsym, argv.Length - 1, argv, root, dataDir, library);
                if (code < 0)
                    throw new BadImageFormatException(LoaderFile + " cannot relocate itself");
                if (code != 0 && Step != null)
                    Step("log." + LastLine(Path.Combine(dataDir, "host.log")));
                Step?.Invoke("ended." + code);
            }
            catch (Exception e)
            {
                try { File.AppendAllText(Path.Combine(dataDir, "host.log"), "host: " + e + "\n"); } catch { }
                try { Step?.Invoke("error." + e.Message); } catch { }
                code = 1;
            }
            // The runtime shutdown hangs after the app ends, so the host ends the process itself.
            _exit(code);
            return code;
        }

        // The Host struct of the loader and the library must have the same version. A library in another package, for
        // example the host of a runtime, therefore loads with the loader next to it, which comes from the same build.
        static string LoaderDirectory(string library, string fallback)
        {
            if (!Path.IsPathRooted(library))
                return fallback;
            string directory = Path.GetDirectoryName(library);
            return File.Exists(Path.Combine(directory, LoaderFile)) ? directory : fallback;
        }

        /// <summary>Returns the data directory of the installed package with an optional subfolder.</summary>
        public static string DataDirectory(string dataSub = "") =>
            Path.Combine("/home/owner/apps_rw", Path.GetFileName(PackageRoot()), "data", dataSub);

        static string LoaderBinDirectory()
        {
            if (File.Exists(Path.Combine(AppContext.BaseDirectory, LoaderFile)))
                return AppContext.BaseDirectory;
            string asmDir = Path.GetDirectoryName(typeof(Loader).Assembly.Location);
            if (!string.IsNullOrEmpty(asmDir) && File.Exists(Path.Combine(asmDir, LoaderFile)))
                return asmDir;
            return Path.Combine(PackageRoot(), "bin");
        }

        static string ResolveSymlink(string path)
        {
            string clean = CleanPath(path);
            var target = new byte[Page];
            int length = (int)readlink(clean, target, (UIntPtr)target.Length);
            return length > 0 ? CleanPath(Path.Combine(Path.GetDirectoryName(clean), Encoding.UTF8.GetString(target, 0, length))) : clean;
        }

        // The launcher starts the app from /proc/<pid>/fd/<n>/bin, a link to the package folder.
        static string PackageRoot()
        {
            string aulRoot = Environment.GetEnvironmentVariable("AUL_ROOT_PATH");
            if (!string.IsNullOrEmpty(aulRoot))
                return ResolveSymlink(aulRoot);
            string root = ResolveSymlink(Path.Combine(AppContext.BaseDirectory, ".."));
            if (!File.Exists(Path.Combine(root, "tizen-manifest.xml")))
            {
                string asmDir = Path.GetDirectoryName(typeof(Loader).Assembly.Location);
                if (!string.IsNullOrEmpty(asmDir))
                {
                    string asmRoot = ResolveSymlink(Path.Combine(asmDir, ".."));
                    if (File.Exists(Path.Combine(asmRoot, "tizen-manifest.xml")))
                        return asmRoot;
                }
            }
            return root;
        }

        // Maps the read-only and executable PT_LOAD segments from the file, so the page cache shares the loader code
        // between the app processes. UEP accepts a private executable mapping of the file on Tizen 7. An older TV can
        // refuse it, and then the code is a copy in anonymous memory. The writable segment is always such a copy,
        // because a relocation changes it per process.
        // nix/loader.nix checks that the first segment maps the ELF header at address 0.
        static IntPtr Map(string path, out IntPtr entry)
        {
            byte[] data = File.ReadAllBytes(path);
            if (data.Length < 52 || U32(data, 0) != 0x464c457f || data[4] != 1 || data[5] != 1 || U16(data, 18) != 40)
                throw new BadImageFormatException(LoaderFile + " is not an ELF32 ARM file");
            int phoff = (int)U32(data, 28), phentsize = U16(data, 42), phnum = U16(data, 44);
            int span = 0;
            for (int i = 0; i < phnum; i++)
                if (U32(data, phoff + i * phentsize) == PtLoad)
                    span = Math.Max(span, (int)(U32(data, phoff + i * phentsize + 8) + U32(data, phoff + i * phentsize + 20) + Page - 1) & -Page);
            IntPtr bias = mmap(IntPtr.Zero, (UIntPtr)(uint)span, ProtRead | ProtWrite, MapPrivate | MapAnonymous, -1, IntPtr.Zero);
            if (bias == new IntPtr(-1))
                throw new OutOfMemoryException("mmap failed with errno " + Marshal.GetLastWin32Error());
            int fd = open(path, ORdonly);
            if (fd < 0)
                throw new FileNotFoundException(LoaderFile + " cannot open with errno " + Marshal.GetLastWin32Error());

            // Pages that two segments share get the union of both protections.
            var pages = new int[span / Page];
            for (int i = 0; i < phnum; i++)
            {
                int ph = phoff + i * phentsize;
                if (U32(data, ph) != PtLoad)
                    continue;
                int offset = (int)U32(data, ph + 4), vaddr = (int)U32(data, ph + 8), filesz = (int)U32(data, ph + 16), memsz = (int)U32(data, ph + 20);
                uint flags = U32(data, ph + 24);
                // A writable or partly zero segment stays a private copy. A read-only segment maps the file, so the
                // clean pages share. The file offset and the address keep the same page alignment, so one mmap fits.
                if (offset + filesz > data.Length)
                    throw new BadImageFormatException(LoaderFile + " has a segment that ends after the file");
                if ((flags & 2) == 0 && filesz == memsz)
                {
                    int first = vaddr & -Page;
                    int length = ((vaddr + filesz + Page - 1) & -Page) - first;
                    IntPtr at = mmap(bias + first, (UIntPtr)(uint)length, ProtRead | ProtWrite, MapPrivate | MapFixed, fd, (IntPtr)(offset & -Page));
                    if (at == new IntPtr(-1))
                    {
                        copyReason = "mmap-" + Marshal.GetLastWin32Error();
                        Marshal.Copy(data, offset, bias + vaddr, filesz);
                    }
                }
                else
                {
                    Marshal.Copy(data, offset, bias + vaddr, filesz);
                }
                int prot = ((flags & 4) != 0 ? ProtRead : 0) | ((flags & 2) != 0 ? ProtWrite : 0) | ((flags & 1) != 0 ? ProtExec : 0);
                for (int page = vaddr / Page; page < (vaddr + memsz + Page - 1) / Page; page++)
                    pages[page] |= prot;
            }
            close(fd);
            for (int start = 0, end; start < pages.Length; start = end)
            {
                for (end = start + 1; end < pages.Length && pages[end] == pages[start]; end++) { }
                if (mprotect(bias + start * Page, (UIntPtr)(uint)((end - start) * Page), pages[start]) != 0)
                {
                    copyReason = "mprotect-" + Marshal.GetLastWin32Error();
                    CopyAndProtect(bias + start * Page, (end - start) * Page, pages[start]);
                }
                // The kernel stops the flush at a page without access, so each range with code gets its own flush.
                if ((pages[start] & ProtExec) != 0)
                    syscall(ArmCacheFlush, bias + start * Page, bias + end * Page, 0);
            }
            entry = bias + (int)U32(data, 24);
            return bias;
        }

        static string LastLine(string path)
        {
            string[] lines = File.Exists(path) ? File.ReadAllLines(path) : new string[0];
            return lines.Length > 0 ? lines[lines.Length - 1] : "";
        }

        // Replaces a mapping of the file with a copy in anonymous memory, which UEP does not check.
        static void CopyAndProtect(IntPtr address, int size, int protection)
        {
            var content = new byte[size];
            Marshal.Copy(address, content, 0, size);
            IntPtr at = mmap(address, (UIntPtr)(uint)size, ProtRead | ProtWrite, MapPrivate | MapAnonymous | MapFixed, -1, IntPtr.Zero);
            if (at == new IntPtr(-1))
                throw new OutOfMemoryException("mmap of a copy failed with errno " + Marshal.GetLastWin32Error());
            Marshal.Copy(content, 0, address, size);
            if (mprotect(address, (UIntPtr)(uint)size, protection) != 0)
                throw new InvalidOperationException("mprotect of a copy failed with errno " + Marshal.GetLastWin32Error());
        }

        static ushort U16(byte[] data, int offset) => BitConverter.ToUInt16(data, offset);

        static uint U32(byte[] data, int offset) => BitConverter.ToUInt32(data, offset);
    }
}

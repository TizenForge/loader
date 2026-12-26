# The compilers build C and C++ for the soft-float ABI and the glibc of toolchain, and the check refuses a newer function.
{
  runCommand,
  binutils,
  toolchain,
  glibcCheck,
}:
let
  newer = toolchain.override { glibcVersion = "2.38"; };
in
runCommand "toolchain-test"
  {
    nativeBuildInputs = [
      toolchain
      binutils
      glibcCheck
    ];
  }
  ''
    cat > c.c <<'C'
    #define _GNU_SOURCE
    #include <stdio.h>
    #include <stdlib.h>
    #include <string.h>
    #include <sys/stat.h>
    int parse(const char *text, char *copy) {
      struct stat info;
      int number = 0;
      sscanf(text, "%d", &number);
      strncpy(copy, text, 8);
      return stat(text, &info) + (int)strtol(text, 0, 10) + number;
    }
    C
    cat > cc.cc <<'CC'
    #include <stdexcept>
    #include <string>
    #include <thread>
    extern "C" int run() {
      std::string text;
      std::thread thread([&] {
        try {
          throw std::runtime_error("caught");
        } catch (const std::exception &e) {
          text = e.what();
        }
      });
      thread.join();
      return text == "caught" ? 0 : 1;
    }
    CC
    tv-cc -O2 -shared c.c -o libc-test.so
    tv-c++ -O2 -shared cc.cc -o libcc-test.so
    for library in libc-test.so libcc-test.so; do
      readelf -h $library | grep -q 'soft-float ABI'
      ! readelf -A $library | grep -q Tag_ABI_VFP_args || exit 1
    done
    tv-glibc-check ${toolchain.glibcVersion} libc-test.so libcc-test.so

    cat > newer.c <<'C'
    #include <string.h>
    size_t copy(char *to, const char *from) { return strlcpy(to, from, 8); }
    C
    ${newer}/bin/tv-cc -O2 -shared newer.c -o libnewer.so
    if tv-glibc-check ${toolchain.glibcVersion} libnewer.so 2> refused; then
      echo "the check accepted strlcpy for glibc ${toolchain.glibcVersion}"
      exit 1
    fi
    grep -q 'libnewer.so: strlcpy' refused
    tv-glibc-check 2.38 libnewer.so
    touch $out
  ''

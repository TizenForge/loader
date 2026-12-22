#include <cstdlib>
#include <stdexcept>
#include <string>

template <class T> struct Counter {
    static int value;
};
template <class T> int Counter<T>::value = 0;

extern "C" int unique() { return ++Counter<int>::value; }

static int throwing_compare(const void *, const void *) { throw 5; }

extern "C" int throw_through_glibc() {
    int values[] = {2, 1};
    try {
        qsort(values, 2, sizeof *values, throwing_compare);
    } catch (int e) {
        return e;
    }
    return -1;
}

extern "C" int run() {
    try {
        throw std::runtime_error(std::string(77, 'x'));
    } catch (const std::exception &e) {
        return std::string(e.what()).size();
    }
}

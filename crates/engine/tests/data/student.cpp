#include <cstdio>
#include <map>
#include <string>
#include <thread>
using namespace std;

void inThread(map<string, int> prices) {
    prices["tea"]++;
    puts("THREAD");
}

int merge(int left) {
    int i = left;
    while (i < 5) i++;
    puts("BEFORE");
    for (int i = 0; i < 2; i++)
        puts("INSIDE");
    return i;
}

int main() {
    merge(3);
    map<string, int> prices = {{"tea", 10}, {"milk", 20}};
    thread t(inThread, prices);
    t.join();
}

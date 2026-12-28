#include <iostream>
using namespace std;

int main() {
    int* p = new int[3];
    p[0] = 10;
    p[1] = 20;
    p[2] = 30;

    int* best = p;
    best++;
    best++;
    *best = 90;

    delete[] p;

    cout << *best << endl;
    return 0;
}

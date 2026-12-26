#include <iostream>
using namespace std;

// This program is wrong on purpose: it uses memory it has given back.
int main() {
    int* scores = new int[3];
    for (int i = 0; i < 3; i++) {
        scores[i] = (i + 1) * 10;
    }
    int* best = &scores[2];
    cout << "best: " << *best << endl;

    delete[] scores;

    cout << "best: " << *best << endl;  // best still points there
    return 0;
}

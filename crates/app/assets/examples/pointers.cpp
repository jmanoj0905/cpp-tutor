#include <iostream>
using namespace std;

void addByValue(int n) {
    n += 10;  // changes a copy
}

void addByReference(int& n) {
    n += 10;  // changes the caller's variable
}

void addByPointer(int* p) {
    *p += 10;  // changes what p points at
}

int main() {
    int score = 1;
    addByValue(score);
    addByReference(score);
    addByPointer(&score);

    int& alias = score;  // another name for score
    alias = 50;

    int numbers[3] = {7, 8, 9};
    int* p = numbers;
    p++;  // now at numbers[1]
    *p = 80;

    int* heap = new int(5);
    p = heap;
    *p += 1;
    delete heap;

    cout << score << " " << numbers[1] << endl;
    return 0;
}

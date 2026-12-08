#include "reference.hpp"
#include <iostream>
int main(){std::vector<Entity> e={{0,0,0},{128,0,1},{0,128,0},{129,0,1},{4095,4095,1}};auto r=cpu_ai(e);if(!(r[0]==Result{2,1,1,-128,-128})||r[4].count!=0)return 1;std::vector<uint8_t>a(PAGE*2+3),b=a;if(!cpu_dirty(a,b).empty())return 2;b[0]=1;b.back()=2;if(cpu_dirty(a,b)!=std::vector<int>{0,2})return 3;std::cout<<"CPU reference tests PASS\n";}

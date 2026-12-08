#pragma once
#include <cstdint>
#include <vector>
#include <algorithm>
#include <stdexcept>
constexpr int CELL=128, SIDE=32, WORLD=CELL*SIDE, RADIUS=CELL, PAGE=4096;
struct Entity { int x,y,kind; };
struct Result { int count,vehicles,nearest,dx,dy; };
inline bool operator==(const Result&a,const Result&b){return a.count==b.count&&a.vehicles==b.vehicles&&a.nearest==b.nearest&&a.dx==b.dx&&a.dy==b.dy;}
inline std::vector<Result> cpu_ai(const std::vector<Entity>& e){
 std::vector<Result> out(e.size());
 for(int i=0;i<(int)e.size();++i){Result r{0,0,-1,0,0};int best=RADIUS*RADIUS+1;
 for(int j=0;j<(int)e.size();++j){if(i==j)continue;int dx=e[j].x-e[i].x,dy=e[j].y-e[i].y,d=dx*dx+dy*dy;
 if(d>RADIUS*RADIUS)continue; ++r.count;r.vehicles+=e[j].kind==1;r.dx-=dx;r.dy-=dy;
 if(d<best||(d==best&&j<r.nearest)){best=d;r.nearest=j;}}
 out[i]=r;}return out;
}
inline std::vector<Entity> scene(int n){std::vector<Entity> e;uint32_t s=42;auto rnd=[&](){s=s*1664525u+1013904223u;return s;};for(int i=0;i<n;++i){int x=(rnd()>>8)%WORLD,y=(rnd()>>8)%WORLD;e.push_back({x,y,i%4==0});}return e;}
inline std::vector<int> cpu_dirty(const std::vector<uint8_t>& a,const std::vector<uint8_t>& b){if(a.size()!=b.size())throw std::runtime_error("length mismatch");std::vector<int> out;for(size_t p=0;p<a.size();p+=PAGE){size_t end=std::min(p+PAGE,a.size());if(!std::equal(a.begin()+p,a.begin()+end,b.begin()+p))out.push_back(int(p/PAGE));}return out;}

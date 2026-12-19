<script setup>
  import {  ref, onActivated, onDeactivated, onBeforeUnmount } from 'vue'
  import { onBeforeRouteLeave } from 'vue-router';
  import { getBanner } from '../api/other';
  import BannerDetail from './BannerDetail.vue';
  const timer1 = ref(null)
  const timer2 = ref(null)
  const timer3 = ref(null)
  const leftVal = ref(0)
  const imgWidth = ref(35)
  const currentIndex = ref(0)
  const transitionTime = ref(0)
  const bannerTimer1 = ref(false)
  const bannerTimer2 = ref(false)
  const bannerList = ref([{}])
  const detailOpen = ref(false)
  const activeBanner = ref(null)
    //获取轮播图，0为pc端轮播图,此处选择的是ipad端

    onActivated(() => {
        loadData(3)
        bannerStart()
    })

    onDeactivated(() => {
        clearInterval(timer1.value)
        clearTimeout(timer2.value)
        clearTimeout(timer3.value)
        detailOpen.value = false
    })

    onBeforeUnmount(() => {
        clearInterval(timer1.value)
        clearTimeout(timer2.value)
        clearTimeout(timer3.value)
    })

    async function loadData(type) {
        const bannerData = await getBanner(type)
        bannerList.value = bannerData.banners
    }

    onBeforeRouteLeave(() => {
        clearInterval(timer1.value)
    })

    //banner开始轮播
    function bannerStart() {
        clearInterval(timer1.value)
        if (detailOpen.value) return
        timer1.value = setInterval(() => {
            nextImg()
        }, 3000);
    }

    //banner鼠标移入停止计时
    function bannerMouse(mouseEvent) {
        mouseEvent == true ? clearInterval(timer1.value) : bannerStart()
    }

    //banner下一张
    function nextImg() {
        if(leftVal.value == (bannerList.value.length-1) * imgWidth.value) {
            transitionTime.value = 0.8
            leftVal.value += imgWidth.value
            currentIndex.value = 0
            setTimeout(()=>{
                transitionTime.value = 0
                leftVal.value = 0
           },transitionTime.value * 1000)
        } else {
            transitionTime.value = 0.8
            leftVal.value += imgWidth.value
            currentIndex.value++
        }
        bannerTimerFun()
    }

    //banner下方选择条
    function imgSlect(index) {
        bannerTimerFun()
        bannerStart()
        transitionTime.value = 0.8
        leftVal.value = index * imgWidth.value
        currentIndex.value = index
    }

    function nextBanner() {
        bannerStart()
        nextImg()
    }

    //banner右上角计时器
    function bannerTimerFun() {
        clearTimeout(timer2.value)
        clearTimeout(timer3.value)
        bannerTimer1.value = false
        bannerTimer2.value = false
        timer2.value = setTimeout(() => {
            bannerTimer1.value = true
            bannerTimer2.value = true
        }, 1);
        timer2.value = setTimeout(() => {
            bannerTimer1.value = false
        }, 900);
        timer3.value = setTimeout(() => {
            bannerTimer2.value = false
        }, 2900);
    }

    //点击banner查看推荐内容
    function bannerItem(item, index) {
        if (!item) return
        clearInterval(timer1.value)
        currentIndex.value = index
        activeBanner.value = item
        detailOpen.value = true
    }

    function closeDetail() {
        detailOpen.value = false
        bannerStart()
    }
</script>

<template>
  <div>
    <div class="banner">
        <div class="banner-header">
            <div class="banner-title">BREAKING NEWS</div>
            <div class="banner-timer">
                <div class="line"></div>
                <div :class="{'timer': true, 'timer-active': bannerTimer1}">
                    <div :class="{'timer-animation': true, 'timer-animation-active': bannerTimer2}"></div>
                </div>
            </div>
        </div>
        <div class="banner-img" @mouseenter="bannerMouse(true)" @mouseleave="bannerMouse(false)">
            <div class="img-box" :style="{left:`-${leftVal}cqw`,transition:`${transitionTime}s`}">
                <template v-for="(item, index) in bannerList" :key="index">
                    <img v-if="item && (item.pic || item.imageUrl)" @click="bannerItem(item, index)" :src="(item.pic || item.imageUrl) + '?param=720y280'" alt="">
                </template>
                <img v-if="bannerList[0] && (bannerList[0].pic || bannerList[0].imageUrl)" :src="(bannerList[0].pic || bannerList[0].imageUrl) + '?param=720y280'" alt="">
            </div>
        </div>
        <div class="selector-box">
            <div @click="imgSlect(index)" class="selector" v-for="(item, index) in bannerList.length" :key="index">
                <div :class="{'selector-style': true,'selector-style-active': currentIndex == index}"></div>
            </div>
        </div>
        <div class="banner-next" @click="nextBanner()"></div>
      </div>
      <BannerDetail :open="detailOpen" :banner="activeBanner" @close="closeDetail"></BannerDetail>
  </div>
</template>

<style scoped lang="scss">
  .banner{
        position: relative;
        .banner-img{
            width: 35cqw;
            height: 13.7cqw;
            position: relative;
            overflow: hidden;
            box-shadow: 0 8px 22px rgba(0, 0, 0, 0.16);
            .img-box{
                width: 100%;
                display: flex;
                flex-direction: row;
                justify-content: flex-start;
                align-items: flex-start;
                position: absolute;
                top: 0px;
                left: 0px;
                img{
                    width: 35cqw;
                    height: 13.7cqw;
                    object-fit: cover;
                    flex-shrink: 0;
                    &:hover{
                        cursor: pointer;
                    }
                }
            }
        }
        .selector-box{
            width: 100%;
            height: 0.4cqw;
            display: flex;
            flex-direction: row;
            align-items: center;
            position: absolute;
            bottom: -1cqw;
            .selector{
                padding: 1.2cqw 0.6cqw 1.2cqw 0;
                &:hover{
                    cursor: pointer;
                    .selector-style{
                        height: 0.3cqw;
                        background-color: black;
                        opacity: 1;
                    }
                }
                .selector-style{
                    width: 2.2cqw;
                    height: 1px;
                    background-color: rgb(106, 106, 106);
                    opacity: 0.5;
                    transition: 0.3s;
                }
                .selector-style-active{
                    width: 4.5cqw;
                    height: 0.3cqw;
                    background-color: black;
                    opacity: 1;
                    transition-delay: 0.05s;
                }
            }
        }
        .banner-header{
            width: 100%;
            display: flex;
            flex-direction: row;
            justify-content: space-between;
            align-items: center;
            position: absolute;
            top: -1.4cqw;
            left: 0;
            .banner-title{
                padding: 0.1cqw 4cqw 0.1cqw 0.2cqw;
                background-color: black;
                font: 0.65cqw Geometos;
                color: white;
            }
            .banner-timer{
                margin-right: -8px;
                display: flex;
                flex-direction: row;
                align-items: center;
                .line{
                    width: 9cqw;
                    height: 0.5px;
                    background-color: black;
                }
                .timer{
                    width: 0.8cqw;
                    height: 0.8cqw;
                    border: 1px solid black;
                    position: relative;
                    right: -0.6cqw;
                    transition: 0s;
                    .timer-animation{
                        width: 0px;
                        height: 0px;
                        background-color: black;
                        position: absolute;
                        top: 50%;
                        left: 50%;
                        transform: translate(-50%, -50%);
                    }
                    .timer-animation-active{
                        animation: timer-animation-active 3s linear;
                    }
                    @keyframes timer-animation-active {
                        86%{opacity: 1;}
                        88%{opacity: 0;}
                        90%{opacity: 1;}
                        92%{opacity: 0;}
                        94%{opacity: 1;}
                        96%{opacity: 0;}
                        98%{opacity: 1;}
                        100%{width: 0.8cqw;height: 0.8cqw;opacity: 0;}
                    }
                }
                .timer-active{
                    transform: rotate(180deg);
                    transition: 0.8s;
                }
            }
        }
        .banner-next{
            width: 4cqw;
            height: 4cqw;
            border: {
                right: 1px solid black;
                bottom: 1px solid black;
            };
            position: absolute;
            right: -0.9cqw;
            bottom: -0.9cqw;
            transition: 0.3s;
            &:hover{
                cursor: pointer;
                right: -1.1cqw;
                bottom: -1.1cqw;
            }
        }
    }
</style>